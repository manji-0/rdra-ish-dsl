import RdraIsh.Deep.Local3Move
import RdraIsh.Deep.Local3Built
import RdraIsh.Deep.Local3Del
import RdraIsh.Deep.Local2Inj
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The soundness of the local check of `Core₃ₐ`

docs/design/lean-deep-compile.md, "Core₃". A model that passes `check3` steps as its split model
`M3`, which passes `Core₂ₐ`'s check: a one-row action as itself, a two-entity one as its parent's
update or create, then its child's create with the parent's row as its owner (`succ2_split`). Under each
binding the built two-entity action steps as its two parts (`two_step`), each of which is a
binding of an action of `M3` (`bind_step2`). A step that creates a row and moves an existing child
to it (`moves`) is its two parts and then the move of the child's owner, which `M3` has no step
for: the built step's assignment of the owner var (`two_step_bR`, `enc1_moveRow`,
`two_act_stepR`). So a reachable state is no longer one of `M3`; it keeps `Inv3`
(`reach_inv3`), which the move keeps too (`Inv3.move`).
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
  · unfold Model.succ2 Model.succ2R at h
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
theorem mem_succ_at (hs : M.splits = []) (hp : M.pathFree = true) {m : Nat} {s t : State}
    (j : Nat) :
    (∃ l, (l, t) ∈ M.succ m s ∧ l.act = j) ↔
      ∃ a, M.acts[j]? = some a ∧ ∃ l, (l, t) ∈ M.branch m s a j := by
  rw [Model.succ_pathFree hp]
  unfold Model.succBase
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

/-- The parent's row is present after its update or create. -/
theorem present_after_main {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoAct M a o k eo) {m : Nat} {e : Ent}
    {s : State} {i : Nat} (hi : i ∈ a.slots s) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) :
    i ∈ (s.put a.ent i r1).presentSlots a.ent := by
  obtain ⟨hil, hex⟩ := Act.ex_of_mem_slots hi
  have hmain := mainAct_mem ha h.other
  obtain ⟨p, -, -, -, rfl⟩ := (mem_post_nc (a := paramAct (mainAct a)) h.kind_ne
    (h.copies.main) r1).mp hr1
  simp only [State.presentSlots, List.mem_filter, List.mem_range, State.length_rows_put]
  refine ⟨hil, ?_⟩
  rw [State.row_put_same _ _ _ _ (State.lt_length_of_rows' hil) hil]
  rcases h.kind with hu | hc
  · simp only [hu, reduceCtorEq, ↓reduceIte] at hex
    simp [pickRow, startRow, paramAct, mainAct, hu, hex]
  · simp [pickRow, startRow, paramAct, mainAct, hc]

/-- The main row's owners are the one choice of its part. -/
theorem main_owner_mem {a : Act} {o : Other} {k : Nat} {eo : Ent} (hc1 : Core1 (M2 (M3 M)))
    (ha : a ∈ M.acts) (h : TwoAct M a o k eo) {e : Ent} (he : M.ents[a.ent]? = some e)
    (s : State) : e.baseOwners ∈ (paramAct (mainAct a)).ownerChoices e s := by
  rcases h.kind with hu | hcr
  · simp [Act.ownerChoices, paramAct, mainAct, hu]
  · have hcr' : (paramAct (mainAct a)).kind = .create := by simp [paramAct, mainAct, hcr]
    rw [ownerChoices_create hc1 (List.mem_map_of_mem (mainAct_mem ha h.other)) hcr']
    have hopt := h.keys hcr e he
    have hf : e.keys.filter (!·.optional) = [] := by
      rw [List.filter_eq_nil_iff]
      intro kk hkk
      simp [hopt kk hkk]
    rw [hf]
    simp only [List.map_nil, cartesian, List.map_cons, List.mem_singleton]
    exact (fill_optional e.keys [] hopt).symm

/-- The first of the two steps of `M3` a two-entity step of `Core₃ₐ` takes. -/
theorem main_step_M3 {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (hc1 : Core1 (M2 (M3 M))) (ha : a ∈ M.acts) (h : TwoAct M a o k eo) {m : Nat} {s : State} {e : Ent}
    (he : M.ents[a.ent]? = some e) {i : Nat} (hi : i ∈ a.slots s)
    (hpc : parentCond M s (mainAct a) i e.baseOwners = true) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) :
    ∃ l, (l, s.put a.ent i r1) ∈ (M3 M).succ m s := by
  obtain ⟨jm, hjm⟩ := List.mem_iff_getElem?.mp (mainAct_mem ha h.other)
  obtain ⟨l, hl, -⟩ := (succ_core2a_label h3 jm).mpr ⟨mainAct a, hjm, e, he, i, hi,
    fun hd => absurd hd h.kind_ne, e.baseOwners, main_owner_mem hc1 ha h he s, hpc, r1, hr1,
    rfl⟩
  exact ⟨l, hl⟩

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
  · exact main_step_M3 h3 hc1 ha h he hi hpc hr1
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
      parentCond_childAct _ _ o _ _ h.otherQ, r2, by rw [hrow]; exact hr2, rfl⟩
    exact ⟨l, hl⟩

/-! ## The built steps -/

theorem eval_acts (T : TS) (X : List Action) {S t : Built.State} {P : List Nat} :
    ∀ (g : Built.Pred) (B : List Nat),
      ({ T with acts := X } : TS).eval S t P B g = T.eval S t P B g
  | .tt, _ => by simp [TS.eval]
  | .ff, _ => by simp [TS.eval]
  | .cmp l op r, B => by simp only [TS.eval]; rfl
  | .inn x ys, B => by simp only [TS.eval]; rfl
  | .not p, B => by simp only [TS.eval, eval_acts T X p B]
  | .and ps, B => by
    simp only [TS.eval]
    congr 1; funext ⟨p, hp⟩; exact eval_acts T X p B
  | .or ps, B => by
    simp only [TS.eval]
    congr 1; funext ⟨p, hp⟩; exact eval_acts T X p B
  | .all e p, B => by
    simp only [TS.eval]
    congr 1; funext k; rw [eval_acts T X p]; rfl
  | .any e p, B => by
    simp only [TS.eval]
    congr 1; funext k; rw [eval_acts T X p]; rfl
  | .count e p op n, B => by
    simp only [TS.eval]
    congr 4; funext k; rw [eval_acts T X p]; rfl

theorem eval_T3 : (T3 M T).eval = T.eval := by
  funext S t P B g
  exact eval_acts T _ g B

/-- The successors of built action `b` from `S`. -/
def stepOf (T : TS) (b : Action) (S : Built.State) : List Built.State :=
  (T.bindings S b.params).flatMap fun bd =>
    (T.effects b bd S).filter fun t => b.guards.all fun g => T.eval S t bd [] g

theorem stepOf_T3 (b : Action) (S : Built.State) : stepOf (T3 M T) b S = stepOf T b S := by
  simp only [stepOf, eval_T3]
  rfl

theorem exists_bindings_two {S : Built.State} {b : Action} {p0 p1 : Param} {pm pc : Nat}
    (hps : b.params = [p0, p1]) (hcase : (pm = 0 ∧ pc = 1) ∨ (pm = 1 ∧ pc = 0))
    (d d' : Param) (P : Nat → Nat → Prop) :
    (∃ bd ∈ T.bindings S b.params, P (bd.getD pm 0) (bd.getD pc 0)) ↔
      ∃ x ∈ T.candidates S (b.params.getD pm d), ∃ y ∈ T.candidates S (b.params.getD pc d'),
        P x y := by
  rw [hps]
  simp only [TS.bindings, List.foldr_cons, List.foldr_nil, List.mem_flatMap, List.mem_map,
    List.mem_singleton]
  rcases hcase with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
  · constructor
    · rintro ⟨_, ⟨x, hx, _, ⟨y, hy, _, rfl, rfl⟩, rfl⟩, hP⟩
      exact ⟨x, hx, y, hy, hP⟩
    · rintro ⟨x, hx, y, hy, hP⟩
      exact ⟨_, ⟨x, hx, _, ⟨y, hy, _, rfl, rfl⟩, rfl⟩, hP⟩
  · constructor
    · rintro ⟨_, ⟨x, hx, _, ⟨y, hy, _, rfl, rfl⟩, rfl⟩, hP⟩
      exact ⟨y, hy, x, hx, hP⟩
    · rintro ⟨y, hy, x, hx, hP⟩
      exact ⟨_, ⟨x, hx, _, ⟨y, hy, _, rfl, rfl⟩, rfl⟩, hP⟩

/-- `bind_step2` for an action of `M3`, read on the built system and the model it splits. -/
theorem bind_step3 (hc : Base1 (M2 (M3 M)) (T3 M T) β) (h3 : Core2a (M3 M)) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} (ha : a ∈ (M3 M).acts) {b : Action}
    (hab : actOk2 (M3 M) (T3 M T) β.intMax a b = true) {e : Ent} (he : M.ents[a.ent]? = some e)
    {k : Nat} (hk : k ∈ a.slots s) {ps : List Nat}
    (hc1 : a.kind = .create → ps ∈ parentChoices e s) (hc2 : a.kind ≠ .create → ps = [])
    (t : Built.State) :
    t ∈ (T.effects b (k :: ps) (enc1 M T s)).filter
        (fun t => b.guards.all fun g => T.eval (enc1 M T s) t (k :: ps) [] g) ↔
      parentCond M s a k (ownersOf a e ps) = true ∧
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
        ∃ r ∈ (paramAct a).post β.intMax e rowHolds (fun _ _ _ => none) (ownersOf a e ps)
            (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have := bind_step2 (M := M3 M) (T := T3 M T) hc h3 hI ha hab he hk hc1 hc2 t
  rw [eval_T3] at this
  exact this

/-! ## One action -/

/-- What `check2` on the split gives the steps of one action. -/
structure Split3 (M : Model) (T : TS) (β : Bounds) : Prop where
  base : Base1 (M2 (M3 M)) (T3 M T) β
  core : (M3 M).core2a = true
  acts : ∀ a ∈ (M3 M).acts, ∃ b, (T3 M T).acts.find? (·.name == a.name) = some b ∧
    actOk2 (M3 M) (T3 M T) β.intMax a b = true
  names : ((T3 M T).acts.map (·.name)).Nodup' = true
  mnames : (M.acts.map (·.name)).Nodup' = true

theorem Split3.h2 (h : Split3 M T β) : Core2a (M3 M) := Core2a.of h.core

theorem branch_two {m : Nat} {s : State} {a : Act} {o : Other} (hao : a.other = some o) (k : Nat) :
    M.branch m s a k = M.succ2 m s a k o := by
  simp [Model.branch, hao]

/-- The built action of a one-row action of `Core₃ₐ` steps as the model action. -/
theorem one_act_step (hs : Split3 M T β) {a : Act} {b : Action} (ha : a ∈ M.acts)
    (hao : a.other = none) (hb : b ∈ T.acts) (hn : b.name = a.name) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.branch β.intMax s a ja) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  have ha3 := oneAct_mem ha hao
  have hmf : M.acts.find? (·.name == b.name) = some a := by
    rw [hn]; exact find?_name (name := (·.name)) hs.mnames ha
  have hb3 : b ∈ (T3 M T).acts := List.mem_flatMap.mpr ⟨b, hb, by simp [splitB, hmf, hao]⟩
  obtain ⟨b', hf, hab⟩ := hs.acts a ha3
  rw [← hn, find?_name (name := (·.name)) hs.names hb3] at hf
  cases hf
  obtain ⟨j', hj'⟩ := List.mem_iff_getElem?.mp ha3
  have hact := act_step2 (M := M3 M) (T := T3 M T) hs.base h3 hI ha3 hab t
  have hst : t ∈ stepOf T b (enc1 M T s) ↔
      t ∈ ((T3 M T).bindings (enc1 (M3 M) (T3 M T) s) b.params).flatMap (fun bd => ((T3 M T).effects b bd (enc1 (M3 M) (T3 M T) s)).filter fun t =>
        b.guards.all fun g => (T3 M T).eval (enc1 (M3 M) (T3 M T) s) t bd [] g) := by
    rw [← stepOf_T3 (M := M)]; rfl
  rw [hst, hact]
  constructor
  · rintro ⟨e, he, k, hk, hd, os, hos, hpc, r, hr, rfl⟩
    obtain ⟨l, hl, hla⟩ := (succ_core2a_label h3 j').mpr ⟨a, hj', e, he, k, hk, hd, os, hos, hpc,
      r, hr, rfl⟩
    obtain ⟨a', ha', l', hl'⟩ := (mem_succ_at h3.splits h3.pathFree j').mp ⟨l, hl, hla⟩
    rw [hj'] at ha'; cases ha'
    rw [branch_M3] at hl'
    exact ⟨_, (branch_one hao j' ja _).mp ⟨l', hl'⟩, rfl⟩
  · rintro ⟨t0, hl, rfl⟩
    obtain ⟨l, hl⟩ := (branch_one hao ja j' _).mp hl
    rw [← branch_M3 (M := M)] at hl
    obtain ⟨l', hl', hla⟩ := (mem_succ_at h3.splits h3.pathFree j').mpr ⟨a, hj', l, hl⟩
    obtain ⟨a', ha', e, he, k, hk, hd, os, hos, hpc, r, hr, rfl⟩ :=
      (succ_core2a_label h3 j').mp ⟨l', hl', hla⟩
    rw [hj'] at ha'; cases ha'
    exact ⟨e, he, k, hk, hd, os, hos, hpc, r, hr, rfl⟩

/-- The links of a built two-entity action: none beside a created child; beside an updated one,
some, each on the child's owner var of the parent. -/
theorem twoBOk_links {a : Act} {o : Other} {b : Action} {pm pc : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) :
    (o.kind = .create ∨ a.kind = .create → b.guards.filter (linkG pm pc) = []) ∧
    (o.kind ≠ .create → a.kind ≠ .create → b.guards.filter (linkG pm pc) ≠ [] ∧ ∃ ov,
      ownerVar T (b.params.getD pc ⟨0, .existing⟩).ent (b.params.getD pm ⟨0, .existing⟩).ent =
        some ov ∧ ∀ g ∈ b.guards.filter (linkG pm pc), linkVar pm pc g = some ov) := by
  simp only [twoBOk, hao, htw, Bool.and_eq_true] at hbok
  obtain ⟨-, ⟨⟨hl, -⟩, -⟩, -⟩ := hbok
  refine ⟨fun hc => ?_, fun hc hca => ?_⟩
  · rcases hc with hc | hc
    · rw [if_pos hc] at hl
      simpa using hl
    · by_cases hoc : o.kind = .create
      · rw [if_pos hoc] at hl; simpa using hl
      · rw [if_neg hoc, if_pos hc] at hl; simpa using hl
  · rw [if_neg hc, if_neg hca] at hl
    simp only [Bool.and_eq_true, Bool.not_eq_true', List.isEmpty_eq_false_iff] at hl
    obtain ⟨hne, hov⟩ := hl
    refine ⟨hne, ?_⟩
    split at hov
    · rename_i ov hov'
      refine ⟨ov, hov', fun g hg => ?_⟩
      simpa using (List.all_eq_true.mp hov) g hg
    · cases hov

/-- Under one binding, a built two-entity action that passes `twoBOk` steps where its links hold,
as its parent's part and then its child's. -/
theorem two_step_b (hents : entsOk T = true) {a : Act} {o : Other} {b : Action} {pm pc : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) (hkd : a.kind ≠ .delete) (hmv : moves M a = false) (bd : List Nat) (S t : Built.State) :
    t ∈ (T.effects b bd S).filter (fun t => b.guards.all fun g => T.eval S t bd [] g) ↔
      ((b.guards.filter (linkG pm pc)).all fun g => T.eval S t bd [] g) = true ∧
      ∃ t1 ∈ (T.effects (mainB a b pm) [bd.getD pm 0] S).filter (fun t1 =>
          (mainB a b pm).guards.all fun g => T.eval S t1 [bd.getD pm 0] [] g),
        t ∈ (T.effects (childB M a b pm pc) (childBd M a o bd pm pc) t1).filter (fun t =>
          (childB M a b pm pc).guards.all fun g => T.eval t1 t (childBd M a o bd pm pc) [] g) := by
  obtain ⟨pb, cb, p0, p1, -, -, -, -, hcase⟩ := twoParams_spec htw
  have hpmc : pm ≠ pc := by rcases hcase with ⟨rfl, rfl, -⟩ | ⟨rfl, rfl, -⟩ <;> decide
  have h2 := two_step (twoStep_of hents hao htw hbok hkd bd S) t
  rw [mainB_rest hpmc, childB_rest, restB_eq hmv] at h2
  rw [← h2, List.mem_filter, List.mem_filter, all_partition (linkG pm pc)]
  simp only [Bool.and_eq_true]
  constructor
  · rintro ⟨he, hl, hr⟩
    exact ⟨hl, he, hr⟩
  · rintro ⟨hl, he, hr⟩
    exact ⟨he, hl, hr⟩

/-- `two_step_b` for a built two-entity action that deletes its parent's row. -/
theorem two_step_b_del (hents : entsOk T = true) {a : Act} {o : Other} {b : Action} {pm pc : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) (hkd : a.kind = .delete) (hmv : moves M a = false) (bd : List Nat) (S t : Built.State) :
    t ∈ (T.effects b bd S).filter (fun t => b.guards.all fun g => T.eval S t bd [] g) ↔
      ((b.guards.filter (linkG pm pc)).all fun g => T.eval S t bd [] g) = true ∧
      ∃ t1 ∈ (T.effects (mainB a b pm) [bd.getD pm 0] S).filter (fun t1 =>
          (mainB a b pm).guards.all fun g => T.eval S t1 [bd.getD pm 0] [] g),
        t ∈ (T.effects (childB M a b pm pc) (childBd M a o bd pm pc) t1).filter (fun t =>
          (childB M a b pm pc).guards.all fun g => T.eval t1 t (childBd M a o bd pm pc) [] g) := by
  obtain ⟨pb, cb, p0, p1, -, -, -, -, hcase⟩ := twoParams_spec htw
  have hpmc : pm ≠ pc := by rcases hcase with ⟨rfl, rfl, -⟩ | ⟨rfl, rfl, -⟩ <;> decide
  have h2 := two_step_del (twoStepD_of hents hao htw hbok hkd hmv bd S) t
  rw [mainB_rest hpmc, childB_rest, restB_eq hmv] at h2
  rw [← h2, List.mem_filter, List.mem_filter, all_partition (linkG pm pc)]
  simp only [Bool.and_eq_true]
  constructor
  · rintro ⟨he, hl, hr⟩
    exact ⟨hl, he, hr⟩
  · rintro ⟨hl, he, hr⟩
    exact ⟨he, hl, hr⟩

/-- The built action of a two-entity action of `Core₃ₐ` steps as the model action: under each
binding, as its parent's part and then its child's, each a binding of an action of `M3`. -/
theorem two_act_step (hs : Split3 M T β) (hents : entsOk T = true) {a : Act} {o : Other}
    {b : Action} (ha : a ∈ M.acts) (hao : a.other = some o) (htwo : twoOk M a = true)
    (hok : o.kind = .create) (hmv : moves M a = false)
    (hb : b ∈ T.acts) (hn : b.name = a.name) (hbok : twoBOk M T a b = true) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  obtain ⟨k, eo, h⟩ := TwoAct.of hao htwo hok hmv
  obtain ⟨pm, pc, htw⟩ : ∃ pm pc, twoParams M T a.ent o.ent b = some (pm, pc) := by
    cases htw' : twoParams M T a.ent o.ent b with
    | none => simp [twoBOk, hao, htw'] at hbok
    | some p => exact ⟨p.1, p.2, rfl⟩
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne', hps, hcase⟩ := twoParams_spec htw
  have hne : a.ent ≠ o.ent := fun heq => hne' (Option.some.inj (hpb.symm.trans (heq ▸ hcb)))
  obtain ⟨e, he⟩ : ∃ e, M.ents[a.ent]? = some e := by
    cases hx : M.ents[a.ent]? with
    | none => simp [bent, hx] at hpb
    | some e => exact ⟨e, rfl⟩
  obtain ⟨en, hen⟩ := ent_of_bent hpb
  obtain ⟨enc, henc⟩ := ent_of_bent hcb
  have hroles := hbok
  simp only [twoBOk, hao, htw, Bool.and_eq_true, beq_iff_eq] at hroles
  obtain ⟨⟨hrm, hrc⟩, -⟩ := hroles
  have hpm : b.params.getD pm ⟨0, .existing⟩ =
      ⟨pb, if a.kind = .create then .new else .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, h0, -⟩ | ⟨rfl, rfl, -, h1⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ] at hrm ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  have hpc' : b.params.getD pc ⟨0, .existing⟩ = ⟨cb, .new⟩ := by
    rcases hcase with ⟨rfl, rfl, -, h1⟩ | ⟨rfl, rfl, h0, -⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ] at hrc ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  -- The two parts are actions of the split.
  have hmf : M.acts.find? (·.name == b.name) = some a := by
    rw [hn]; exact find?_name (name := (·.name)) hs.mnames ha
  have hsplit : splitB M T b = [mainB a b pm, childB M a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB M a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB M a b pm pc).name from rfl,
    find?_name (name := (·.name)) hs.names hcB] at hfc
  cases hfc
  have hcase' : (pm = 0 ∧ pc = 1) ∨ (pm = 1 ∧ pc = 0) := by
    rcases hcase with ⟨h1, h2, -⟩ | ⟨h1, h2, -⟩ <;> simp [h1, h2]
  have hmps : (mainAct a).kind = .create → [] ∈ parentChoices e s := by
    intro hcr
    have hopt := h.keys hcr e he
    have hf : e.keys.filter (!·.optional) = [] := by
      rw [List.filter_eq_nil_iff]
      intro kk hkk
      simp [hopt kk hkk]
    simp [parentChoices, hf, cartesian]
  have hck : (childAct a o).kind = .create := by simp [childAct, h.okind]
  -- The bindings: the parent's present slots and the child's lowest absent one.
  have hcm : T.candidates (enc1 M T s) (b.params.getD pm ⟨0, .existing⟩) = a.slots s := by
    rw [hpm]
    exact candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := a) he hpb hen
  have hcc : T.candidates (enc1 M T s) (b.params.getD pc ⟨0, .existing⟩) =
      (childAct a o).slots s := by
    rw [hpc']
    have := candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := childAct a o) h.oent
      hcb henc
    simp only [hck, ↓reduceIte] at this
    exact this
  have hom : ownersOf (mainAct a) e [] = e.baseOwners := ownersOf_main h he
  have hoc : ∀ x, ownersOf (childAct a o) eo [x] = fillOwners eo.keys [x] := by
    intro x; simp [ownersOf, childAct, h.okind]
  have hrow : ∀ x r1 y, (s.put a.ent x r1).row (childAct a o).ent y = s.row o.ent y := by
    intro x r1 y
    show (s.put a.ent x r1).row o.ent y = s.row o.ent y
    simp only [State.row, rows_put_ne hne]
  calc t ∈ stepOf T b (enc1 M T s)
      ↔ ∃ bd ∈ T.bindings (enc1 M T s) b.params,
          (fun x y => ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y, x] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y, x] [] g))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun _ =>
          (two_step_b hents hao htw hbok h.kind_ne hmv bd _ t).trans ?_
        rw [(twoBOk_links hao htw hbok).1 (Or.inl hok)]
        simp [childBd, hok, hmv]
    _ ↔ ∃ x ∈ a.slots s, ∃ y ∈ (childAct a o).slots s,
          ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y, x] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y, x] [] g) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase' ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y, x] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y, x] [] g))).trans ?_
        simp only [hcm, hcc]
    _ ↔ ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
        simp only [succ2_split h3 ha h hne ja]
        constructor
        · rintro ⟨x, hx, y, hy, t1, ht1, ht⟩
          obtain ⟨hpcm, -, r1, hr1, rfl⟩ := (bind_step3 hs.base h3 hI hmain habm he (k := x)
            (ps := []) hx hmps (fun _ => rfl) t1).mp ht1
          rw [hom] at hpcm hr1
          obtain ⟨l1, hl1⟩ := main_step_M3 h3 hs.base.core ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨-, -, r2, hr2, rfl⟩ := (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y)
            (ps := [x]) (by rw [slots_put_ne hne]; exact hy)
            (fun _ => (parentChoices_two h _ x).mpr (present_after_main h3 ha h hx hr1))
            (fun hcr => absurd hck hcr) t).mp ht
          rw [hoc, hrow] at hr2
          exact ⟨_, ⟨e, he, x, hx, hpcm, r1, hr1, y, hy, r2, hr2, rfl⟩, rfl⟩
        · rintro ⟨t0, ⟨e', he', x, hx, hpcm, r1, hr1, y, hy, r2, hr2, rfl⟩, rfl⟩
          rw [he] at he'; cases he'
          obtain ⟨l1, hl1⟩ := main_step_M3 h3 hs.base.core ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          refine ⟨x, hx, y, hy, enc1 M T (s.put a.ent x r1), ?_, ?_⟩
          · exact (bind_step3 hs.base h3 hI hmain habm he (k := x) (ps := []) hx
              hmps (fun _ => rfl) _).mpr
              ⟨by rw [hom]; exact hpcm, fun hd => absurd hd h.kind_ne, r1,
                by rw [hom]; exact hr1, rfl⟩
          · exact (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y) (ps := [x])
              (by rw [slots_put_ne hne]; exact hy)
              (fun _ => (parentChoices_two h _ x).mpr (present_after_main h3 ha h hx hr1))
              (fun hcr => absurd hck hcr) _).mpr
              ⟨parentCond_childAct _ _ o _ _ h.otherQ,
                fun hd => absurd hd (by simp [childAct, h.okind]), r2,
                by rw [hoc, hrow]; exact hr2, rfl⟩

/-! ## A step that updates a child -/

theorem linkVar_spec {pm pc ov : Nat} {g : Pred} (h : linkVar pm pc g = some ov) :
    g = .cmp (.slot ov (.param pc)) .eq (.index (.param pm)) := by
  unfold linkVar at h
  split at h
  · rename_i ov' p q
    split at h
    · rename_i hpq
      obtain ⟨rfl, rfl⟩ := hpq
      cases h
      rfl
    · cases h
  · cases h

/-- A link of a built two-entity action reads whether the child's row names the parent's slot. -/
theorem link_eval (hs : Split3 M T β) {s : State} (hI : Inv1 M T β.intMax s) {a : Act} {o : Other}
    {k : Nat} {eo : Ent} (hoent : M.ents[o.ent]? = some eo)
    (hkey : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent) {pb cb ov : Nat} (hpb : bent M T a.ent = some pb)
    (hcb : bent M T o.ent = some cb) (hov : ownerVar T cb pb = some ov) {enc : Built.Ent}
    (henc : T.ent? cb = some enc) {pm pc : Nat} {g : Pred} (hg : linkVar pm pc g = some ov)
    {bd : List Nat} (hy : bd.getD pc 0 < enc.slots) (t : Built.State) :
    T.eval (enc1 M T s) t bd [] g =
      ((s.row o.ent (bd.getD pc 0)).owners.getD k none == some (bd.getD pm 0)) := by
  obtain ⟨key, hkey, hkp⟩ := hkey
  rw [linkVar_spec hg]
  obtain ⟨x, hx, hxd, hq⟩ := owner_cmp (M := M3 M) (T := T3 M T) hs.base hI (i := o.ent)
    hoent hcb henc hkey (by rw [hkp]; exact hpb) hov hy
  have hx' : T.var? ov = some x := hx
  simp only [TS.eval, TS.operand, TS.slotAt, hx', Option.map_some, compareOps, hxd]
  exact hq _

theorem mem_bindings_two {S : Built.State} {b : Action} {p0 p1 : Param} {pm pc : Nat}
    (hps : b.params = [p0, p1]) (hcase : (pm = 0 ∧ pc = 1) ∨ (pm = 1 ∧ pc = 0))
    {bd : List Nat} (hbd : bd ∈ T.bindings S b.params) (d : Param) :
    bd.getD pc 0 ∈ T.candidates S (b.params.getD pc d) := by
  rw [hps] at hbd ⊢
  simp only [TS.bindings, List.foldr_cons, List.foldr_nil, List.mem_flatMap, List.mem_map,
    List.mem_singleton] at hbd
  obtain ⟨x, hx, _, ⟨y, hy, _, rfl, rfl⟩, rfl⟩ := hbd
  rcases hcase with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
  · exact hy
  · exact hx

/-- The first of the two steps of `M3` a two-entity step that updates a child takes. -/
theorem main_step_M3U {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (ha : a ∈ M.acts) (h : TwoActU M a o k eo) {m : Nat} {s : State} {e : Ent}
    (he : M.ents[a.ent]? = some e) {i : Nat} (hi : i ∈ a.slots s)
    (hpc : parentCond M s (mainAct a) i e.baseOwners = true) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) :
    ∃ l, (l, s.put a.ent i r1) ∈ (M3 M).succ m s := by
  obtain ⟨jm, hjm⟩ := List.mem_iff_getElem?.mp (mainAct_mem ha h.other)
  obtain ⟨l, hl, -⟩ := (succ_core2a_label h3 jm).mpr ⟨mainAct a, hjm, e, he, i, hi,
    fun hd => by simp [mainAct, h.kind] at hd, e.baseOwners,
    by simp [Act.ownerChoices, paramAct, mainAct, h.kind], hpc, r1, hr1, rfl⟩
  exact ⟨l, hl⟩

/-- The second of the two steps of `M3` a two-entity step that updates a child takes. -/
theorem child_step_M3U {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (ha : a ∈ M.acts) (h : TwoActU M a o k eo) (hne : a.ent ≠ o.ent) {m : Nat} {s : State}
    {i : Nat} {r1 : Row} {j : Nat} (hj : j ∈ (childAct a o).slots s) {r2 : Row}
    (hr2 : r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
      (s.row o.ent j)) :
    ∃ l, (l, (s.put a.ent i r1).put o.ent j r2) ∈ (M3 M).succ m (s.put a.ent i r1) := by
  obtain ⟨jc, hjc⟩ := List.mem_iff_getElem?.mp (childAct_mem ha h.other)
  have hrow : (s.put a.ent i r1).row (childAct a o).ent j = s.row o.ent j := by
    show (s.put a.ent i r1).row o.ent j = s.row o.ent j
    simp only [State.row, rows_put_ne hne]
  obtain ⟨l, hl, -⟩ := (succ_core2a_label (m := m) (s := s.put a.ent i r1)
    (t := (s.put a.ent i r1).put o.ent j r2) h3 jc).mpr ⟨childAct a o, hjc, eo, h.oent, j,
    by rw [slots_put_ne hne]; exact hj,
    fun hd => by simp [childAct, h.okind] at hd, eo.baseOwners,
    by simp [Act.ownerChoices, paramAct, childAct, h.okind],
    parentCond_childAct _ _ o _ _ h.otherQ, r2, by rw [hrow]; exact hr2, rfl⟩
  exact ⟨l, hl⟩

theorem all_const {α : Type} {l : List α} {f : α → Bool} {c : Bool} (hl : l ≠ [])
    (h : ∀ x ∈ l, f x = c) : l.all f = c := by
  cases l with
  | nil => exact absurd rfl hl
  | cons x xs =>
    have hx := h x (List.mem_cons_self ..)
    cases c
    · simp only [List.all_cons, hx, Bool.false_and]
    · rw [List.all_eq_true]
      intro y hy
      exact h y hy

/-- The built action of a two-entity action of `Core₃ₐ` that updates a child steps as the model
action: under each binding where the child names the parent, as its parent's part and then its
child's, each a binding of an action of `M3`. -/
theorem two_act_stepU (hs : Split3 M T β) (hents : entsOk T = true) {a : Act} {o : Other}
    {b : Action} (ha : a ∈ M.acts) (hao : a.other = some o) (htwo : twoOk M a = true)
    (hou : o.kind = .update) (hku : a.kind = .update)
    (hb : b ∈ T.acts) (hn : b.name = a.name) (hbok : twoBOk M T a b = true) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  obtain ⟨k, eo, h⟩ := TwoActU.of hao htwo hou hku
  obtain ⟨pm, pc, htw⟩ : ∃ pm pc, twoParams M T a.ent o.ent b = some (pm, pc) := by
    cases htw' : twoParams M T a.ent o.ent b with
    | none => simp [twoBOk, hao, htw'] at hbok
    | some p => exact ⟨p.1, p.2, rfl⟩
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne', hps, hcase⟩ := twoParams_spec htw
  have hne : a.ent ≠ o.ent := fun heq => hne' (Option.some.inj (hpb.symm.trans (heq ▸ hcb)))
  obtain ⟨e, he⟩ : ∃ e, M.ents[a.ent]? = some e := by
    cases hx : M.ents[a.ent]? with
    | none => simp [bent, hx] at hpb
    | some e => exact ⟨e, rfl⟩
  obtain ⟨en, hen⟩ := ent_of_bent hpb
  obtain ⟨enc, henc⟩ := ent_of_bent hcb
  have hroles := hbok
  simp only [twoBOk, hao, htw, Bool.and_eq_true, beq_iff_eq] at hroles
  obtain ⟨⟨hrm, hrc⟩, -⟩ := hroles
  have hpm : b.params.getD pm ⟨0, .existing⟩ = ⟨pb, .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, h0, -⟩ | ⟨rfl, rfl, -, h1⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ, h.kind, hou] at hrm ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  have hpc' : b.params.getD pc ⟨0, .existing⟩ = ⟨cb, .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, -, h1⟩ | ⟨rfl, rfl, h0, -⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ, hou] at hrc ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  obtain ⟨hlne, ov, hov, hlv⟩ := (twoBOk_links hao htw hbok).2 (by rw [hou]; decide) (by rw [h.kind]; decide)
  rw [hpc', hpm] at hov
  -- The two parts are actions of the split.
  have hmf : M.acts.find? (·.name == b.name) = some a := by
    rw [hn]; exact find?_name (name := (·.name)) hs.mnames ha
  have hsplit : splitB M T b = [mainB a b pm, childB M a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB M a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB M a b pm pc).name from rfl,
    find?_name (name := (·.name)) hs.names hcB] at hfc
  cases hfc
  have hcase' : (pm = 0 ∧ pc = 1) ∨ (pm = 1 ∧ pc = 0) := by
    rcases hcase with ⟨h1, h2, -⟩ | ⟨h1, h2, -⟩ <;> simp [h1, h2]
  have hmk : (mainAct a).kind ≠ .create := by simp [mainAct, h.kind]
  have hck : (childAct a o).kind ≠ .create := by simp [childAct, h.okind]
  -- The bindings: the parent's present slots and the child's.
  have hcm : T.candidates (enc1 M T s) (b.params.getD pm ⟨0, .existing⟩) = a.slots s := by
    rw [hpm]
    have := candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := a) he hpb hen
    simp only [h.kind, reduceCtorEq, ↓reduceIte] at this
    exact this
  have hcc : T.candidates (enc1 M T s) (b.params.getD pc ⟨0, .existing⟩) =
      (childAct a o).slots s := by
    rw [hpc']
    have := candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := childAct a o) h.oent
      hcb henc
    simp only [hck, ↓reduceIte] at this
    exact this
  have hom : ownersOf (mainAct a) e [] = e.baseOwners := by simp [ownersOf, mainAct, h.kind]
  have hoc : ownersOf (childAct a o) eo [] = eo.baseOwners := by
    simp [ownersOf, childAct, h.okind]
  have hrow : ∀ x r1 y, (s.put a.ent x r1).row (childAct a o).ent y = s.row o.ent y := by
    intro x r1 y
    show (s.put a.ent x r1).row o.ent y = s.row o.ent y
    simp only [State.row, rows_put_ne hne]
  calc t ∈ stepOf T b (enc1 M T s)
      ↔ ∃ bd ∈ T.bindings (enc1 M T s) b.params,
          (fun x y => ((s.row o.ent y).owners.getD k none == some x) = true ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun hbd =>
          (two_step_b hents hao htw hbok (by rw [h.kind]; decide) (by simp [moves, h.other, h.kind, h.okind]) bd _ t).trans ?_
        have hy : bd.getD pc 0 < enc.slots := by
          have := mem_bindings_two hps hcase' hbd ⟨0, .existing⟩
          rw [hpc'] at this
          exact candidates_lt henc this
        rw [all_const hlne fun g hg => link_eval hs hI h.oent h.key hpb hcb hov henc (hlv g hg) hy t]
        simp [childBd, hou]
    _ ↔ ∃ x ∈ a.slots s, ∃ y ∈ (childAct a o).slots s,
          ((s.row o.ent y).owners.getD k none == some x) = true ∧
          ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y] [] g) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase'
          ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => ((s.row o.ent y).owners.getD k none == some x) = true ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))).trans ?_
        simp only [hcm, hcc]
    _ ↔ ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
        simp only [succ2_splitU h3 ha h ja, beq_iff_eq]
        constructor
        · rintro ⟨x, hx, y, hy, hown, t1, ht1, ht⟩
          obtain ⟨hpcm, -, r1, hr1, rfl⟩ := (bind_step3 hs.base h3 hI hmain habm he (k := x)
            (ps := []) hx (fun hcr => absurd hcr hmk) (fun _ => rfl) t1).mp ht1
          rw [hom] at hpcm hr1
          obtain ⟨l1, hl1⟩ := main_step_M3U h3 ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨-, -, r2, hr2, rfl⟩ := (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y)
            (ps := []) (by rw [slots_put_ne hne]; exact hy)
            (fun hcr => absurd hcr hck) (fun _ => rfl) t).mp ht
          rw [hoc, hrow] at hr2
          exact ⟨_, ⟨e, he, x, hx, hpcm, r1, hr1, y, hy, hown, r2, hr2, rfl⟩, rfl⟩
        · rintro ⟨t0, ⟨e', he', x, hx, hpcm, r1, hr1, y, hy, hown, r2, hr2, rfl⟩, rfl⟩
          rw [he] at he'; cases he'
          obtain ⟨l1, hl1⟩ := main_step_M3U h3 ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          refine ⟨x, hx, y, hy, hown, enc1 M T (s.put a.ent x r1), ?_, ?_⟩
          · exact (bind_step3 hs.base h3 hI hmain habm he (k := x) (ps := []) hx
              (fun hcr => absurd hcr hmk) (fun _ => rfl) _).mpr
              ⟨by rw [hom]; exact hpcm, fun hd => by simp [mainAct, h.kind] at hd, r1,
                by rw [hom]; exact hr1, rfl⟩
          · exact (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y) (ps := [])
              (by rw [slots_put_ne hne]; exact hy)
              (fun hcr => absurd hcr hck) (fun _ => rfl) _).mpr
              ⟨parentCond_childAct _ _ o _ _ h.otherQ,
                fun hd => by simp [childAct, h.okind] at hd, r2,
                by rw [hoc, hrow]; exact hr2, rfl⟩

/-! ## A step that deletes a row and updates a child -/

/-- The first of the two steps of `M3` a two-entity step that deletes a row and updates a child
takes. -/
theorem main_step_M3D {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (ha : a ∈ M.acts) (h : TwoActD M a o k eo) {m : Nat} {s : State} {e : Ent}
    (he : M.ents[a.ent]? = some e) {i : Nat} (hi : i ∈ a.slots s)
    (hd : M.deleteOk s a.ent i = true)
    (hpc : parentCond M s (mainAct a) i e.baseOwners = true) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) :
    ∃ l, (l, s.put a.ent i r1) ∈ (M3 M).succ m s := by
  obtain ⟨jm, hjm⟩ := List.mem_iff_getElem?.mp (mainAct_mem ha h.other)
  obtain ⟨l, hl, -⟩ := (succ_core2a_label h3 jm).mpr ⟨mainAct a, hjm, e, he, i, hi,
    fun _ => hd, e.baseOwners,
    by simp [Act.ownerChoices, paramAct, mainAct, h.kind], hpc, r1, hr1, rfl⟩
  exact ⟨l, hl⟩

/-- The second of the two steps of `M3` a two-entity step that deletes a row and updates a child
takes. -/
theorem child_step_M3D {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (ha : a ∈ M.acts) (h : TwoActD M a o k eo) (hne : a.ent ≠ o.ent) {m : Nat} {s : State}
    {i : Nat} {r1 : Row} {j : Nat} (hj : j ∈ (childAct a o).slots s) {r2 : Row}
    (hr2 : r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
      (s.row o.ent j)) :
    ∃ l, (l, (s.put a.ent i r1).put o.ent j r2) ∈ (M3 M).succ m (s.put a.ent i r1) := by
  obtain ⟨jc, hjc⟩ := List.mem_iff_getElem?.mp (childAct_mem ha h.other)
  have hrow : (s.put a.ent i r1).row (childAct a o).ent j = s.row o.ent j := by
    show (s.put a.ent i r1).row o.ent j = s.row o.ent j
    simp only [State.row, rows_put_ne hne]
  obtain ⟨l, hl, -⟩ := (succ_core2a_label (m := m) (s := s.put a.ent i r1)
    (t := (s.put a.ent i r1).put o.ent j r2) h3 jc).mpr ⟨childAct a o, hjc, eo, h.oent, j,
    by rw [slots_put_ne hne]; exact hj,
    fun hd => by simp [childAct, h.okind] at hd, eo.baseOwners,
    by simp [Act.ownerChoices, paramAct, childAct, h.okind],
    parentCond_childAct _ _ o _ _ h.otherQ, r2, by rw [hrow]; exact hr2, rfl⟩
  exact ⟨l, hl⟩

/-- The built action of a two-entity action of `Core₃ₐ` that deletes a row and updates a child steps as the model
action: under each binding where the child names the parent, as its parent's part and then its
child's, each a binding of an action of `M3`. -/
theorem two_act_stepD (hs : Split3 M T β) (hents : entsOk T = true) {a : Act} {o : Other}
    {b : Action} (ha : a ∈ M.acts) (hao : a.other = some o) (htwo : twoOk M a = true)
    (hou : o.kind = .update) (hkd : a.kind = .delete)
    (hb : b ∈ T.acts) (hn : b.name = a.name) (hbok : twoBOk M T a b = true) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  obtain ⟨k, eo, h⟩ := TwoActD.of hao htwo hou hkd
  obtain ⟨pm, pc, htw⟩ : ∃ pm pc, twoParams M T a.ent o.ent b = some (pm, pc) := by
    cases htw' : twoParams M T a.ent o.ent b with
    | none => simp [twoBOk, hao, htw'] at hbok
    | some p => exact ⟨p.1, p.2, rfl⟩
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne', hps, hcase⟩ := twoParams_spec htw
  have hne : a.ent ≠ o.ent := fun heq => hne' (Option.some.inj (hpb.symm.trans (heq ▸ hcb)))
  obtain ⟨e, he⟩ : ∃ e, M.ents[a.ent]? = some e := by
    cases hx : M.ents[a.ent]? with
    | none => simp [bent, hx] at hpb
    | some e => exact ⟨e, rfl⟩
  obtain ⟨en, hen⟩ := ent_of_bent hpb
  obtain ⟨enc, henc⟩ := ent_of_bent hcb
  have hroles := hbok
  simp only [twoBOk, hao, htw, Bool.and_eq_true, beq_iff_eq] at hroles
  obtain ⟨⟨hrm, hrc⟩, -⟩ := hroles
  have hpm : b.params.getD pm ⟨0, .existing⟩ = ⟨pb, .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, h0, -⟩ | ⟨rfl, rfl, -, h1⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ, h.kind, hou] at hrm ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  have hpc' : b.params.getD pc ⟨0, .existing⟩ = ⟨cb, .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, -, h1⟩ | ⟨rfl, rfl, h0, -⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ, hou] at hrc ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  obtain ⟨hlne, ov, hov, hlv⟩ := (twoBOk_links hao htw hbok).2 (by rw [hou]; decide) (by rw [h.kind]; decide)
  rw [hpc', hpm] at hov
  -- The two parts are actions of the split.
  have hmf : M.acts.find? (·.name == b.name) = some a := by
    rw [hn]; exact find?_name (name := (·.name)) hs.mnames ha
  have hsplit : splitB M T b = [mainB a b pm, childB M a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB M a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB M a b pm pc).name from rfl,
    find?_name (name := (·.name)) hs.names hcB] at hfc
  cases hfc
  have hcase' : (pm = 0 ∧ pc = 1) ∨ (pm = 1 ∧ pc = 0) := by
    rcases hcase with ⟨h1, h2, -⟩ | ⟨h1, h2, -⟩ <;> simp [h1, h2]
  have hmk : (mainAct a).kind ≠ .create := by simp [mainAct, h.kind]
  have hck : (childAct a o).kind ≠ .create := by simp [childAct, h.okind]
  -- The bindings: the parent's present slots and the child's.
  have hcm : T.candidates (enc1 M T s) (b.params.getD pm ⟨0, .existing⟩) = a.slots s := by
    rw [hpm]
    have := candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := a) he hpb hen
    simp only [h.kind, reduceCtorEq, ↓reduceIte] at this
    exact this
  have hcc : T.candidates (enc1 M T s) (b.params.getD pc ⟨0, .existing⟩) =
      (childAct a o).slots s := by
    rw [hpc']
    have := candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := childAct a o) h.oent
      hcb henc
    simp only [hck, ↓reduceIte] at this
    exact this
  have hom : ownersOf (mainAct a) e [] = e.baseOwners := by simp [ownersOf, mainAct, h.kind]
  have hoc : ownersOf (childAct a o) eo [] = eo.baseOwners := by
    simp [ownersOf, childAct, h.okind]
  have hrow : ∀ x r1 y, (s.put a.ent x r1).row (childAct a o).ent y = s.row o.ent y := by
    intro x r1 y
    show (s.put a.ent x r1).row o.ent y = s.row o.ent y
    simp only [State.row, rows_put_ne hne]
  calc t ∈ stepOf T b (enc1 M T s)
      ↔ ∃ bd ∈ T.bindings (enc1 M T s) b.params,
          (fun x y => ((s.row o.ent y).owners.getD k none == some x) = true ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun hbd =>
          (two_step_b_del hents hao htw hbok h.kind (by simp [moves, h.other, h.kind, h.okind]) bd _ t).trans ?_
        have hy : bd.getD pc 0 < enc.slots := by
          have := mem_bindings_two hps hcase' hbd ⟨0, .existing⟩
          rw [hpc'] at this
          exact candidates_lt henc this
        rw [all_const hlne fun g hg => link_eval hs hI h.oent h.key hpb hcb hov henc (hlv g hg) hy t]
        simp [childBd, hou]
    _ ↔ ∃ x ∈ a.slots s, ∃ y ∈ (childAct a o).slots s,
          ((s.row o.ent y).owners.getD k none == some x) = true ∧
          ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y] [] g) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase'
          ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => ((s.row o.ent y).owners.getD k none == some x) = true ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))).trans ?_
        simp only [hcm, hcc]
    _ ↔ ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
        simp only [succ2_splitD h3 ha h ja, beq_iff_eq]
        constructor
        · rintro ⟨x, hx, y, hy, hown, t1, ht1, ht⟩
          obtain ⟨hpcm, hdk, r1, hr1, rfl⟩ := (bind_step3 hs.base h3 hI hmain habm he (k := x)
            (ps := []) hx (fun hcr => absurd hcr hmk) (fun _ => rfl) t1).mp ht1
          rw [hom] at hpcm hr1
          have hdo := hdk h.kind
          obtain ⟨l1, hl1⟩ := main_step_M3D h3 ha h he hx hdo hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨-, -, r2, hr2, rfl⟩ := (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y)
            (ps := []) (by rw [slots_put_ne hne]; exact hy)
            (fun hcr => absurd hcr hck) (fun _ => rfl) t).mp ht
          rw [hoc, hrow] at hr2
          exact ⟨_, ⟨e, he, x, hx, hdo, hpcm, r1, hr1, y, hy, hown, r2, hr2, rfl⟩, rfl⟩
        · rintro ⟨t0, ⟨e', he', x, hx, hdo, hpcm, r1, hr1, y, hy, hown, r2, hr2, rfl⟩, rfl⟩
          rw [he] at he'; cases he'
          obtain ⟨l1, hl1⟩ := main_step_M3D h3 ha h he hx hdo hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          refine ⟨x, hx, y, hy, hown, enc1 M T (s.put a.ent x r1), ?_, ?_⟩
          · exact (bind_step3 hs.base h3 hI hmain habm he (k := x) (ps := []) hx
              (fun hcr => absurd hcr hmk) (fun _ => rfl) _).mpr
              ⟨by rw [hom]; exact hpcm, fun _ => hdo, r1,
                by rw [hom]; exact hr1, rfl⟩
          · exact (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y) (ps := [])
              (by rw [slots_put_ne hne]; exact hy)
              (fun hcr => absurd hcr hck) (fun _ => rfl) _).mpr
              ⟨parentCond_childAct _ _ o _ _ h.otherQ,
                fun hd => by simp [childAct, h.okind] at hd, r2,
                by rw [hoc, hrow]; exact hr2, rfl⟩

/-! ## A step that creates a row and moves an existing child to it -/

/-- What `twoBOk` gives of a built step that `moves`: one assignment of the child's owner var
from the parent's param, the unlink guards on that var (some iff the key is `.optional()`), no
guard that reads it on the successor, and no other effect that writes it. -/
theorem twoBOk_moves {a : Act} {o : Other} {b : Action} {pm pc : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) (hmv : moves M a = true) :
    ∃ ov k, ownerVar T (b.params.getD pc ⟨0, .existing⟩).ent
        (b.params.getD pm ⟨0, .existing⟩).ent = some ov ∧
      o.link = .parentOf k ∧
      b.effects.filter (isMove M a pm pc) = [.assign ov pc (.param pm)] ∧
      (∀ g ∈ b.guards.filter (isUnlink M a pc), unlinkVar pc g = some ov) ∧
      ((b.guards.filter (isUnlink M a pc)).isEmpty = !(o.kind == .update && M.keyOptional o.ent k)) ∧
      (∀ g ∈ b.guards, ov ∉ g.nextVars) ∧
      (∀ x ∈ b.effects, isMove M a pm pc x = false → x.var? ≠ some ov) := by
  simp only [twoBOk, hao, htw, Bool.and_eq_true] at hbok
  obtain ⟨-, ⟨⟨-, hm⟩, -⟩, -⟩ := hbok
  rw [hmv, Bool.not_true, Bool.false_or] at hm
  split at hm
  · rename_i ov k hov hlk
    simp only [Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at hm
    obtain ⟨⟨⟨⟨hmap, hun⟩, hemp⟩, hnext⟩, heff⟩ := hm
    refine ⟨ov, k, hov, hlk, ?_, fun g hg => by simpa using hun g hg, by simpa using hemp,
      fun g hg => by simpa using hnext g hg, fun x hx hxm => by simpa [hxm] using heff x hx⟩
    have hall : ∀ x ∈ b.effects.filter (isMove M a pm pc), ∃ v, x = .assign v pc (.param pm) :=
      fun x hx => let ⟨v, hv, _⟩ := isMove_row (List.mem_filter.mp hx).2; ⟨v, hv⟩
    generalize b.effects.filter (isMove M a pm pc) = L at hmap hall
    match L, hmap, hall with
    | [], hmap, _ => simp at hmap
    | x :: y :: L', hmap, _ => simp at hmap
    | [x], hmap, hall =>
      obtain ⟨v, rfl⟩ := hall x (List.mem_singleton_self _)
      simp only [List.map_cons, List.map_nil, List.cons.injEq, and_true] at hmap
      simp only [Built.Eff.var?, Option.some.injEq] at hmap
      rw [hmap]
  · cases hm

/-- The value an assignment of owner var `v` from a param bound to slot `q` writes. -/
def moveVal (T : TS) (v q : Nat) : Nat :=
  match (T.var? v).map (·.dom) with
  | some (Dom.inst _ true) => q + 1
  | _ => q

/-- Under one binding, a built step that `moves` is its unlink guards, its parent's part, then its
child's part, and then the assignment of the child's owner var. -/
theorem two_step_bR (hents : entsOk T = true) {a : Act} {o : Other} {b : Action} {pm pc ov : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) (hmv : moves M a = true) (hkd : a.kind ≠ .delete)
    (hmove : b.effects.filter (isMove M a pm pc) = [.assign ov pc (.param pm)])
    (hovk : ∃ x c p, T.var? ov = some x ∧ x.kind = .owner c p)
    (hnext : ∀ g ∈ b.guards, ov ∉ g.nextVars)
    (heff : ∀ x ∈ b.effects, isMove M a pm pc x = false → x.var? ≠ some ov)
    (bd : List Nat) (S t : Built.State) :
    t ∈ (T.effects b bd S).filter (fun t => b.guards.all fun g => T.eval S t bd [] g) ↔
      ((b.guards.filter (isUnlink M a pc)).all fun g => T.eval S t bd [] g) = true ∧
      ∃ t1 ∈ (T.effects (mainB a b pm) [bd.getD pm 0] S).filter (fun t1 =>
          (mainB a b pm).guards.all fun g => T.eval S t1 [bd.getD pm 0] [] g),
        ∃ t2 ∈ (T.effects (childB M a b pm pc) (childBd M a o bd pm pc) t1).filter (fun t2 =>
          (childB M a b pm pc).guards.all fun g => T.eval t1 t2 (childBd M a o bd pm pc) [] g),
          t = setV t2 ov (bd.getD pc 0) (moveVal T ov (bd.getD pm 0)) := by
  obtain ⟨pb, cb, p0, p1, -, -, -, -, hcase⟩ := twoParams_spec htw
  have hpmc : pm ≠ pc := by rcases hcase with ⟨rfl, rfl, -⟩ | ⟨rfl, rfl, -⟩ <;> decide
  have hts := twoStep_of hents hao htw hbok hkd bd S
  have h2 := two_step hts
  rw [mainB_rest hpmc, childB_rest] at h2
  have hnolink : ∀ g ∈ b.guards, linkG pm pc g = false := by
    intro g hg
    have hoc' : o.kind = .create ∨ a.kind = .create := by
      simp only [moves, hao, Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq] at hmv
      rcases hmv with ⟨h1, -⟩ | ⟨h1, -⟩
      · exact Or.inr h1
      · exact Or.inl h1
    have := (twoBOk_links hao htw hbok).1 hoc'
    rw [List.filter_eq_nil_iff] at this
    simpa using this g hg
  obtain ⟨xo, co, po, hxo, hxok⟩ := hovk
  have hmv_eq : ∀ x ∈ b.effects, isMove M a pm pc x = true → x = .assign ov pc (.param pm) := by
    intro x hx hm
    have : x ∈ b.effects.filter (isMove M a pm pc) := List.mem_filter.mpr ⟨hx, hm⟩
    rw [hmove] at this
    simpa using this
  have hsp : SplitOk T b bd S (fun x => !isMove M a pm pc x) (fun v => v != ov) := by
    refine ⟨fun x hx => ?_, fun x hx w hw => ?_, fun x hx c hc => ?_, fun x hx hP v hv => ?_⟩
    · cases hm : isMove M a pm pc x
      · exact hts.split.del x (List.mem_filter.mpr ⟨hx, by simp [hm]⟩)
      · rw [hmv_eq x hx hm]; rfl
    · cases hm : isMove M a pm pc x
      · rcases effW_var hw with ⟨v, hv, hwv⟩ | ⟨p, en, rfl, hen, hwe⟩
        · have hne := heff x hx hm
          rw [hwv]
          simp only [Bool.not_false, bne_iff_ne, ne_eq]
          intro hvo; subst hvo; exact hne (by simpa using hv)
        · rw [hwe]
          obtain ⟨⟨xe, hxe, hxek⟩, -⟩ := entsOk_spec hents hen
          simp only [Bool.not_false, bne_iff_ne, ne_eq]
          intro heq
          rw [heq, hxo] at hxe
          cases hxe
          rw [hxok] at hxek
          cases hxek
      · rw [hmv_eq x hx hm] at hw
        rcases effW_var hw with ⟨v, hv, hwv⟩ | ⟨p, en, he, -, -⟩
        · simp only [Built.Eff.var?, Option.mem_def, Option.some.injEq] at hv
          subst hv; simp [hwv]
        · cases he
    · have hcv := effC_var hc
      cases hm : isMove M a pm pc x
      · have hne := heff x hx hm
        simp only [Bool.not_false, bne_iff_ne, ne_eq]
        intro hvo; rw [hvo] at hcv; exact hne (by simpa using hcv)
      · rw [hmv_eq x hx hm] at hcv
        simp only [Built.Eff.var?, Option.mem_def, Option.some.injEq] at hcv
        simp [hcv]
    · have hm : isMove M a pm pc x = true := by simpa using hP
      rw [hmv_eq x hx hm] at hv
      simp [effReads] at hv
  have hsplit := effects_split hsp t
  have hrest : T.effects { b with effects := b.effects.filter fun x => !isMove M a pm pc x } bd S =
      T.effects (restB M a b pm pc) bd S := rfl
  have hmoveE : ∀ t2, T.effects { b with effects := b.effects.filter fun x => !!isMove M a pm pc x }
      bd t2 = [setV t2 ov (bd.getD pc 0) (moveVal T ov (bd.getD pm 0))] := by
    intro t2
    have hf : (b.effects.filter fun x => !!isMove M a pm pc x) = [.assign ov pc (.param pm)] := by
      rw [← hmove]; congr 1; funext x; simp
    simp only [TS.effects, hf, List.foldl_cons, List.foldl_nil, TS.effStep, List.filter_nil,
      List.map_nil, List.foldl_nil, TS.picks, List.map_cons, TS.applyPick]
    rfl
  have hguards : ∀ t2 (L : List Pred), (∀ g ∈ L, g ∈ b.guards) → (L.all fun g => T.eval S
      (setV t2 ov (bd.getD pc 0) (moveVal T ov (bd.getD pm 0))) bd [] g) =
      (L.all fun g => T.eval S t2 bd [] g) := by
    intro t2 L hL
    apply all_congr_mem'
    intro g hg'
    have hg := hL g hg'
    apply eval_next_congr g []
    intro v hv k
    apply getV_setV_ne
    left; intro hvo; subst hvo; exact hnext g hg hv
  have hrestG : (restB M a b pm pc).guards = b.guards.filter fun g => !isUnlink M a pc g := by
    simp only [restB]
    apply List.filter_congr
    intro g hg
    rw [hnolink g hg]; rfl
  rw [List.mem_filter, hsplit]
  constructor
  · rintro ⟨⟨t2, ht2, ht⟩, hg⟩
    rw [hmoveE] at ht
    simp only [List.mem_singleton] at ht
    subst ht
    rw [all_partition (isUnlink M a pc), Bool.and_eq_true] at hg
    refine ⟨hg.1, (h2 t2).mp (List.mem_filter.mpr ⟨by rw [← hrest]; exact ht2, ?_⟩) |>.imp
      fun t1 ⟨ht1, ht2'⟩ => ⟨ht1, t2, ht2', rfl⟩⟩
    have := hg.2
    rw [hrestG, ← hguards t2 _ fun g hg => (List.mem_filter.mp hg).1]
    exact this
  · rintro ⟨hu, t1, ht1, t2, ht2, rfl⟩
    have hb2 := (h2 t2).mpr ⟨t1, ht1, ht2⟩
    obtain ⟨he2, hg2⟩ := List.mem_filter.mp hb2
    refine ⟨⟨t2, by rw [hrest]; exact he2, by rw [hmoveE]; simp⟩, ?_⟩
    rw [all_partition (isUnlink M a pc), Bool.and_eq_true]
    refine ⟨hu, ?_⟩
    rw [hrestG] at hg2
    rw [hguards t2 _ fun g hg => (List.mem_filter.mp hg).1]
    exact hg2

theorem put_put_same (s : State) (e i : Nat) (r r' : Row) :
    (s.put e i r).put e i r' = s.put e i r' := by
  unfold State.put State.rows
  by_cases he : e < s.length
  · simp [List.getD_eq_getElem?_getD, List.getElem?_set_self he, List.set_set]
  · simp [List.set_eq_of_length_le (Nat.le_of_not_lt he)]

/-- The encoding of rows ignores owners: moving one leaves `enc` as it is. -/
theorem enc_moveRow {s : State} {i y k x : Nat} (hi : i < s.length)
    (hyl : y < (s.rows i).length) :
    enc M T (s.put i y (moveRow (s.row i y) k x)) = enc M T s := by
  have hrow : ∀ bi e i' j, encRow T bi e ((s.put i y (moveRow (s.row i y) k x)).row i' j) =
      encRow T bi e (s.row i' j) := by
    intro bi e i' j
    by_cases h : i' = i ∧ j = y
    · obtain ⟨rfl, rfl⟩ := h
      rw [State.row_put_same _ _ _ _ hi hyl]; rfl
    · rw [State.row_put_other _ _ _ _ _ _ ((Decidable.not_and_iff_not_or_not).mp h)]
  simp only [enc, hrow]

/-- Moving a child's owner on key `k` to slot `x` sets the key's owner var at the child's slot to
`x`'s encoding. -/
theorem enc1_moveRow (hn : (T.ents.map (·.name)).Nodup' = true) {s : State} {i bi : Nat}
    {e : Ent} {en : Built.Ent} (hm : ment M T bi = some i) (he : M.ents[i]? = some e)
    (hen : T.ent? bi = some en) {y : Nat} (hy : y < en.slots) (hi : i < s.length)
    (hyl : y < (s.rows i).length) {k : Nat} {key : Key} (hkey : e.keys[k]? = some key)
    {pb ov : Nat} (hki : keyIdx M T e pb = some k) (hov : ownerVar T bi pb = some ov)
    {xv : Var} (hxv : T.var? ov = some xv) (hdom : xv.dom = .inst pb key.optional)
    (huniq : ∀ v xx, T.var? v = some xx → xx.kind = .owner bi pb → v = ov)
    (hkl : k < (s.row i y).owners.length) (x : Nat) :
    enc1 M T (s.put i y (moveRow (s.row i y) k x)) =
      setV (enc1 M T s) ov y (moveVal T ov x) := by
  have hO : setV (enc1 M T s) ov y (moveVal T ov x) =
      setOwners T [x] y [.assign ov 0 (.param 0)] (zmap (ownerCols M T s) (enc M T s)) := rfl
  rw [hO]
  unfold enc1
  rw [enc_moveRow (M := M) (k := k) (x := x) hi hyl]
  obtain ⟨xo, hxo, hxok⟩ := ownerVar_spec hov
  rw [hxv] at hxo; cases hxo
  have hrow' : (s.put i y (moveRow (s.row i y) k x)).row i y = moveRow (s.row i y) k x :=
    State.row_put_same _ _ _ _ hi hyl
  refine (fin_owner hn hm rfl (fun en' hen' => by rw [hen] at hen'; cases hen'; exact hy)
    (fun o ho => ⟨ov, 0, .param 0, by simpa using ho, xv, pb, hxv, hxok⟩)
    (enc M T s) enc_length ?_).symm
  intro v xx pb' hx hk
  by_cases hvo : v = ov
  · rw [hvo] at hx ⊢
    rw [hxv] at hx; cases hx
    rw [hxok] at hk
    simp only [Built.VKind.owner.injEq] at hk
    obtain ⟨-, rfl⟩ := hk
    have hlen : ov < (zmap (ownerCols M T s) (enc M T s)).length := by
      rw [zmap_length, enc_length]; exact (List.getElem?_eq_some_iff.mp hxv).1
    rw [getV_setOwners_one (p := 0) (rhs := .param 0) [.assign ov 0 (.param 0)]
      (by simp [assignsTo]) _ hlen ?_]
    · rw [ownerAt_put_same hm he hki hkey hi hyl]
      simp only [Option.getD_some, moveRow, ownerVal, List.getD_eq_getElem?_getD,
        List.getElem?_set_self hkl, hxv, Option.map_some, hdom, encOwner, Option.getD_some]
      cases key.optional <;> simp
    · rw [zmap_getD _ _ (by rw [enc_length]; exact (List.getElem?_eq_some_iff.mp hxv).1)]
      simp [ownerCols, hxv, hxok, hen, hy]
  · rw [getV_setOwners_none [.assign ov 0 (.param 0)] (by simp [assignsTo, Ne.symm hvo])]
    have hvl : v < (enc M T s).length := by
      rw [enc_length]; exact (List.getElem?_eq_some_iff.mp hx).1
    rw [getV_zmap_owner hx hk hen hy hvl]
    congr 1
    simp only [ownerAt, hm, he, Option.bind_some, hrow']
    cases hk' : keyIdx M T e pb' with
    | none => rfl
    | some ki' =>
      have hne : ki' ≠ k := by
        intro hkk; subst hkk
        obtain ⟨key1, hk1, hb1⟩ := keyIdx_spec hk'
        obtain ⟨key2, hk2, hb2⟩ := keyIdx_spec hki
        rw [hk1] at hk2; cases hk2
        rw [hb1] at hb2; cases hb2
        exact hvo (huniq v xx hx hk)
      simp only [Option.bind_some, moveRow, List.getD_eq_getElem?_getD,
        List.getElem?_set_ne (Ne.symm hne)]

theorem unlinkVar_spec {pc ov : Nat} {g : Pred} (h : unlinkVar pc g = some ov) :
    g = .cmp (.slot ov (.param pc)) .eq (.lit 0) := by
  unfold unlinkVar at h
  split at h
  · rename_i ov' p
    split at h
    · rename_i hp
      cases h; rw [hp]
    · cases h
  · cases h

/-- An unlink guard of a built step that `moves` reads on `enc1 s` whether the child has no owner
on the key. -/
theorem unlink_eval (hs : Split3 M T β) {s : State} (hI : Inv1 M T β.intMax s) {a : Act}
    {o : Other} {k : Nat} {eo : Ent} (hoent : M.ents[o.ent]? = some eo)
    (hkey : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent)
    (hopt : M.keyOptional o.ent k = true) {pb cb ov : Nat} (hpb : bent M T a.ent = some pb)
    (hcb : bent M T o.ent = some cb) (hov : ownerVar T cb pb = some ov) {enc : Built.Ent}
    (henc : T.ent? cb = some enc) {pc : Nat} {g : Pred} (hg : unlinkVar pc g = some ov)
    {bd : List Nat} (hy : bd.getD pc 0 < enc.slots) (t : Built.State) :
    T.eval (enc1 M T s) t bd [] g = ((s.row o.ent (bd.getD pc 0)).owners.getD k none == none) := by
  obtain ⟨key, hkey, hkp⟩ := hkey
  have hko : key.optional = true := by
    simpa [Model.keyOptional, hoent, hkey] using hopt
  rw [unlinkVar_spec hg]
  obtain ⟨x, hx, hxd, hq⟩ := owner_cmp (M := M3 M) (T := T3 M T) hs.base hI (i := o.ent)
    hoent hcb henc hkey (by rw [hkp]; exact hpb) hov hy
  have hx' : T.var? ov = some x := hx
  simp only [TS.eval, TS.operand, TS.slotAt, hx', Option.map_some, compareOps, hxd, numericDom,
    Dom.numeric]
  rw [hko] at hq
  have hq' : ∀ q, ((Dom.inst pb true).slotOf (getV (enc1 M T s) ov (bd.getD pc 0)) == some q) =
      ((s.row o.ent (bd.getD pc 0)).owners.getD k none == some q) := hq
  generalize getV (enc1 M T s) ov (bd.getD pc 0) = v at hq' ⊢
  cases hown : (s.row o.ent (bd.getD pc 0)).owners.getD k none with
  | none =>
    have hv : v = 0 := by
      by_cases hv : v = 0
      · exact hv
      · have := hq' (v - 1)
        rw [hown] at this
        simp [Dom.slotOf, hv] at this
    subst hv; rfl
  | some q =>
    have := hq' q
    simp only [hown, beq_self_eq_true, beq_iff_eq] at this
    have hv : v ≠ 0 := by
      intro hv; subst hv; simp [Dom.slotOf] at this
    cases v with
    | zero => exact absurd rfl hv
    | succ n => rfl

/-- The main row's owners in a step that `moves`: its base owners, its keys being `.optional()`. -/
theorem main_owner_memR {a : Act} {o : Other} {k : Nat} {eo : Ent} (hc1 : Core1 (M2 (M3 M)))
    (ha : a ∈ M.acts) (h : TwoActR M a o k eo) {e : Ent} (he : M.ents[a.ent]? = some e)
    (s : State) : e.baseOwners ∈ (paramAct (mainAct a)).ownerChoices e s := by
  have hcr' : (paramAct (mainAct a)).kind = .create := by simp [paramAct, mainAct, h.kind]
  rw [ownerChoices_create hc1 (List.mem_map_of_mem (mainAct_mem ha h.other)) hcr']
  have hopt := h.keys e he
  have hf : e.keys.filter (!·.optional) = [] := by
    rw [List.filter_eq_nil_iff]
    intro kk hkk
    simp [hopt kk hkk]
  rw [hf]
  simp only [List.map_nil, cartesian, List.map_cons, List.mem_singleton]
  exact (fill_optional e.keys [] hopt).symm

/-- The first of the steps of `M3` a step that `moves` takes: the parent's create. -/
theorem main_step_M3R {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (hc1 : Core1 (M2 (M3 M))) (ha : a ∈ M.acts) (h : TwoActR M a o k eo) {m : Nat} {s : State}
    {e : Ent} (he : M.ents[a.ent]? = some e) {i : Nat} (hi : i ∈ a.slots s)
    (hpc : parentCond M s (mainAct a) i e.baseOwners = true) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) :
    ∃ l, (l, s.put a.ent i r1) ∈ (M3 M).succ m s := by
  obtain ⟨jm, hjm⟩ := List.mem_iff_getElem?.mp (mainAct_mem ha h.other)
  obtain ⟨l, hl, -⟩ := (succ_core2a_label h3 jm).mpr ⟨mainAct a, hjm, e, he, i, hi,
    fun hd => by simp [mainAct, h.kind] at hd, e.baseOwners, main_owner_memR hc1 ha h he s, hpc,
    r1, hr1, rfl⟩
  exact ⟨l, hl⟩

/-- The second of the steps of `M3` a step that `moves` takes: the child's update. -/
theorem child_step_M3R {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (ha : a ∈ M.acts) (h : TwoActR M a o k eo) (hne : a.ent ≠ o.ent) {m : Nat} {s : State}
    {i : Nat} {r1 : Row} {j : Nat} (hj : j ∈ (childAct a o).slots s) {r2 : Row}
    (hr2 : r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
      (s.row o.ent j)) :
    ∃ l, (l, (s.put a.ent i r1).put o.ent j r2) ∈ (M3 M).succ m (s.put a.ent i r1) := by
  obtain ⟨jc, hjc⟩ := List.mem_iff_getElem?.mp (childAct_mem ha h.other)
  have hrow : (s.put a.ent i r1).row (childAct a o).ent j = s.row o.ent j := by
    show (s.put a.ent i r1).row o.ent j = s.row o.ent j
    simp only [State.row, rows_put_ne hne]
  obtain ⟨l, hl, -⟩ := (succ_core2a_label (m := m) (s := s.put a.ent i r1)
    (t := (s.put a.ent i r1).put o.ent j r2) h3 jc).mpr ⟨childAct a o, hjc, eo, h.oent, j,
    by rw [slots_put_ne hne]; exact hj,
    fun hd => by simp [childAct, h.okind] at hd, eo.baseOwners,
    by simp [Act.ownerChoices, paramAct, childAct, h.okind],
    parentCond_childAct _ _ o _ _ h.otherQ, r2, by rw [hrow]; exact hr2, rfl⟩
  exact ⟨l, hl⟩

/-- The built action of a step of `Core₃ₐ` that creates a row and moves an existing child to it
steps as the model action: under each binding, its unlink guards, its parent's part and its
child's part, each a binding of an action of `M3`, then the move of the child's owner. -/
theorem two_act_stepR (hs : Split3 M T β) (hents : entsOk T = true) {a : Act} {o : Other}
    {b : Action} (ha : a ∈ M.acts) (hao : a.other = some o) (htwo : twoOk M a = true)
    (hou : o.kind = .update) (hkc : a.kind = .create)
    (hb : b ∈ T.acts) (hn : b.name = a.name) (hbok : twoBOk M T a b = true) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  obtain ⟨k, eo, h⟩ := TwoActR.of hao htwo hou hkc
  have hmv : moves M a = true := by simp [moves, hkc, hao, hou]
  obtain ⟨pm, pc, htw⟩ : ∃ pm pc, twoParams M T a.ent o.ent b = some (pm, pc) := by
    cases htw' : twoParams M T a.ent o.ent b with
    | none => simp [twoBOk, hao, htw'] at hbok
    | some p => exact ⟨p.1, p.2, rfl⟩
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne', hps, hcase⟩ := twoParams_spec htw
  have hne : a.ent ≠ o.ent := fun heq => hne' (Option.some.inj (hpb.symm.trans (heq ▸ hcb)))
  obtain ⟨e, he⟩ : ∃ e, M.ents[a.ent]? = some e := by
    cases hx : M.ents[a.ent]? with
    | none => simp [bent, hx] at hpb
    | some e => exact ⟨e, rfl⟩
  obtain ⟨en, hen⟩ := ent_of_bent hpb
  obtain ⟨enc, henc⟩ := ent_of_bent hcb
  have hroles := hbok
  simp only [twoBOk, hao, htw, Bool.and_eq_true, beq_iff_eq] at hroles
  obtain ⟨⟨hrm, hrc⟩, -⟩ := hroles
  have hpm : b.params.getD pm ⟨0, .existing⟩ =
      ⟨pb, if a.kind = .create then .new else .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, h0, -⟩ | ⟨rfl, rfl, -, h1⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ] at hrm ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  have hpc' : b.params.getD pc ⟨0, .existing⟩ = ⟨cb, .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, -, h1⟩ | ⟨rfl, rfl, h0, -⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ, hou] at hrc ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  obtain ⟨ov, k', hov, hlk, hmove, hunv, hemp, hnext, heff⟩ := twoBOk_moves hao htw hbok hmv
  rw [h.link] at hlk; cases hlk
  rw [hpc', hpm] at hov
  have hovk : ∃ x c p, T.var? ov = some x ∧ x.kind = .owner c p := by
    obtain ⟨x, hx, hxk⟩ := ownerVar_spec hov; exact ⟨x, _, _, hx, hxk⟩
  -- The two parts are actions of the split.
  have hmf : M.acts.find? (·.name == b.name) = some a := by
    rw [hn]; exact find?_name (name := (·.name)) hs.mnames ha
  have hsplit : splitB M T b = [mainB a b pm, childB M a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB M a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB M a b pm pc).name from rfl,
    find?_name (name := (·.name)) hs.names hcB] at hfc
  cases hfc
  have hcase' : (pm = 0 ∧ pc = 1) ∨ (pm = 1 ∧ pc = 0) := by
    rcases hcase with ⟨h1, h2, -⟩ | ⟨h1, h2, -⟩ <;> simp [h1, h2]
  have hmps : (mainAct a).kind = .create → [] ∈ parentChoices e s := by
    intro _
    have hopt := h.keys e he
    have hf : e.keys.filter (!·.optional) = [] := by
      rw [List.filter_eq_nil_iff]
      intro kk hkk
      simp [hopt kk hkk]
    simp [parentChoices, hf, cartesian]
  have hck : (childAct a o).kind ≠ .create := by simp [childAct, h.okind]
  have hcm : T.candidates (enc1 M T s) (b.params.getD pm ⟨0, .existing⟩) = a.slots s := by
    rw [hpm]
    exact candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := a) he hpb hen
  have hcc : T.candidates (enc1 M T s) (b.params.getD pc ⟨0, .existing⟩) =
      (childAct a o).slots s := by
    rw [hpc']
    have := candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := childAct a o) h.oent
      hcb henc
    simp only [hck, ↓reduceIte] at this
    exact this
  have hom : ownersOf (mainAct a) e [] = e.baseOwners := by
    simp only [ownersOf, mainAct, hkc, ↓reduceIte]
    exact fill_optional e.keys [] (h.keys e he)
  have hoc : ownersOf (childAct a o) eo [] = eo.baseOwners := by
    simp [ownersOf, childAct, h.okind]
  have hrow : ∀ x r1 y, (s.put a.ent x r1).row (childAct a o).ent y = s.row o.ent y := by
    intro x r1 y
    show (s.put a.ent x r1).row o.ent y = s.row o.ent y
    simp only [State.row, rows_put_ne hne]
  obtain ⟨key, hkey, hkp⟩ := h.key
  have hpbk : bent M T key.parent = some pb := by rw [hkp]; exact hpb
  -- The unlink guards read whether the child has no owner.
  have hunl : ∀ y, y < enc.slots → ∀ bd : List Nat, bd.getD pc 0 = y →
      (((b.guards.filter (isUnlink M a pc)).all fun g => T.eval (enc1 M T s) t bd [] g) = true ↔
        (M.keyOptional o.ent k = true → (s.row o.ent y).owners.getD k none = none)) := by
    intro y hy bd hbd
    simp only [h.okind, beq_self_eq_true, Bool.true_and] at hemp
    cases hko : M.keyOptional o.ent k
    · rw [hko] at hemp
      have : b.guards.filter (isUnlink M a pc) = [] := by simpa using hemp
      simp [this]
    · rw [hko] at hemp
      have hne0 : b.guards.filter (isUnlink M a pc) ≠ [] := by simpa using hemp
      rw [all_const hne0 fun g hg => unlink_eval hs hI h.oent ⟨key, hkey, hkp⟩ hko hpb hcb hov henc
        (hunv g hg) (bd := bd) (by rw [hbd]; exact hy) t, hbd]
      simp
  -- The move of the owner is the assignment of its var.
  have hmoveE : ∀ x r1 y r2, x ∈ a.slots s → y ∈ (childAct a o).slots s →
      Inv1 M T β.intMax ((s.put a.ent x r1).put o.ent y r2) →
      setV (enc1 M T ((s.put a.ent x r1).put o.ent y r2)) ov y (moveVal T ov x) =
        enc1 M T ((s.put a.ent x r1).put o.ent y (moveRow r2 k x)) := by
    intro x r1 y r2 hx hy hI2
    have hm : ment M T cb = some o.ent := ment_of_bent hs.base.mnames hcb
    obtain ⟨hi0, hlen0, hrows0⟩ := hI2 cb enc o.ent eo henc hm h.oent
    have hyl0 : y < (s.rows o.ent).length := (Act.ex_of_mem_slots hy).1
    have hyl : y < (((s.put a.ent x r1).put o.ent y r2).rows o.ent).length := by
      rw [State.length_rows_put, State.length_rows_put]; exact hyl0
    have hy' : y < enc.slots := by rw [← hlen0]; exact hyl
    have hi1 : o.ent < (s.put a.ent x r1).length := by simpa [State.put] using hi0
    have hyl1 : y < ((s.put a.ent x r1).rows o.ent).length := by
      rw [State.length_rows_put]; exact hyl0
    have hr2 : ((s.put a.ent x r1).put o.ent y r2).row o.ent y = r2 :=
      State.row_put_same _ _ _ _ hi1 hyl1
    obtain ⟨-, hol, -⟩ := hrows0 _ (row_mem hyl)
    have hkl : k < (((s.put a.ent x r1).put o.ent y r2).row o.ent y).owners.length := by
      rw [hol]; exact (List.getElem?_eq_some_iff.mp hkey).1
    obtain ⟨xv, hxv, hdom, -⟩ := owner_cmp (M := M3 M) (T := T3 M T) hs.base hI2 h.oent hcb henc
      hkey hpbk hov hy'
    have hki : keyIdx M T eo pb = some k := keyIdx_of (M := M2 (M3 M)) (T := T3 M T)
      hs.base.core hs.base.mnames (List.mem_of_getElem? h.oent) hkey hpbk
    have := enc1_moveRow (M := M) (T := T) hs.base.tnames hm h.oent henc hy' hi0 hyl hkey hki hov
      hxv hdom (fun v xx hx hk => ownerVar_unique hs.base hov hx hk) hkl x
    rw [hr2, put_put_same] at this
    exact this.symm
  have hslot : ∀ y ∈ (childAct a o).slots s, y < enc.slots := by
    intro y hy
    have hm : ment M T cb = some o.ent := ment_of_bent hs.base.mnames hcb
    obtain ⟨-, hlen, -⟩ := hI cb enc o.ent eo henc hm h.oent
    rw [← hlen]; exact (Act.ex_of_mem_slots hy).1
  calc t ∈ stepOf T b (enc1 M T s)
      ↔ ∃ bd ∈ T.bindings (enc1 M T s) b.params,
          (fun x y => (M.keyOptional o.ent k = true → (s.row o.ent y).owners.getD k none = none) ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            ∃ t2 ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t2 =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t2 [y] [] g),
              t = setV t2 ov y (moveVal T ov x))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun hbd =>
          (two_step_bR hents hao htw hbok hmv (by rw [hkc]; decide) hmove hovk hnext heff bd _ t).trans ?_
        have hy : bd.getD pc 0 < enc.slots := by
          have := mem_bindings_two hps hcase' hbd ⟨0, .existing⟩
          rw [hpc'] at this
          exact candidates_lt henc this
        rw [hunl _ hy bd rfl]
        simp [childBd, hou]
    _ ↔ ∃ x ∈ a.slots s, ∃ y ∈ (childAct a o).slots s,
          (M.keyOptional o.ent k = true → (s.row o.ent y).owners.getD k none = none) ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            ∃ t2 ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t2 =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t2 [y] [] g),
              t = setV t2 ov y (moveVal T ov x) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase'
          ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => (M.keyOptional o.ent k = true → (s.row o.ent y).owners.getD k none = none) ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            ∃ t2 ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t2 =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t2 [y] [] g),
              t = setV t2 ov y (moveVal T ov x))).trans ?_
        simp only [hcm, hcc]
    _ ↔ ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
        simp only [succ2_splitR h3 ha h ja]
        constructor
        · rintro ⟨x, hx, y, hy, hown, t1, ht1, t2, ht2, rfl⟩
          obtain ⟨hpcm, -, r1, hr1, rfl⟩ := (bind_step3 hs.base h3 hI hmain habm he (k := x)
            (ps := []) hx hmps (fun _ => rfl) t1).mp ht1
          rw [hom] at hpcm hr1
          obtain ⟨l1, hl1⟩ := main_step_M3R h3 hs.base.core ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨-, -, r2, hr2, rfl⟩ := (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y)
            (ps := []) (by rw [slots_put_ne hne]; exact hy)
            (fun hcr => absurd hcr hck) (fun _ => rfl) t2).mp ht2
          rw [hoc, hrow] at hr2
          obtain ⟨l2, hl2⟩ := child_step_M3R (i := x) (r1 := r1) h3 ha h hne hy hr2
          have hI2 := inv_succ2 hs.base h3 hI1 hl2
          exact ⟨_, ⟨e, he, x, hx, hpcm, r1, hr1, y, hy, hown, r2, hr2, rfl⟩,
            hmoveE x r1 y r2 hx hy hI2⟩
        · rintro ⟨t0, ⟨e', he', x, hx, hpcm, r1, hr1, y, hy, hown, r2, hr2, rfl⟩, rfl⟩
          rw [he] at he'; cases he'
          obtain ⟨l1, hl1⟩ := main_step_M3R h3 hs.base.core ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨l2, hl2⟩ := child_step_M3R (i := x) (r1 := r1) h3 ha h hne hy hr2
          have hI2 := inv_succ2 hs.base h3 hI1 hl2
          refine ⟨x, hx, y, hy, hown, enc1 M T (s.put a.ent x r1), ?_,
            enc1 M T ((s.put a.ent x r1).put o.ent y r2), ?_, (hmoveE x r1 y r2 hx hy hI2).symm⟩
          · exact (bind_step3 hs.base h3 hI hmain habm he (k := x) (ps := []) hx
              hmps (fun _ => rfl) _).mpr
              ⟨by rw [hom]; exact hpcm, fun hd => by simp [mainAct, hkc] at hd, r1,
                by rw [hom]; exact hr1, rfl⟩
          · exact (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y) (ps := [])
              (by rw [slots_put_ne hne]; exact hy)
              (fun hcr => absurd hcr hck) (fun _ => rfl) _).mpr
              ⟨parentCond_childAct _ _ o _ _ h.otherQ,
                fun hd => by simp [childAct, h.okind] at hd, r2,
                by rw [hoc, hrow]; exact hr2, rfl⟩

theorem main_owner_memO {a : Act} {o : Other} {k : Nat} {eo : Ent} (hc1 : Core1 (M2 (M3 M)))
    (ha : a ∈ M.acts) (h : TwoActO M a o k eo) {e : Ent} (he : M.ents[a.ent]? = some e)
    (s : State) : e.baseOwners ∈ (paramAct (mainAct a)).ownerChoices e s := by
  rcases h.kind with hu | hcr
  · simp [Act.ownerChoices, paramAct, mainAct, hu]
  · have hcr' : (paramAct (mainAct a)).kind = .create := by simp [paramAct, mainAct, hcr]
    rw [ownerChoices_create hc1 (List.mem_map_of_mem (mainAct_mem ha h.other)) hcr']
    have hopt := h.keys hcr e he
    have hf : e.keys.filter (!·.optional) = [] := by
      rw [List.filter_eq_nil_iff]
      intro kk hkk
      simp [hopt kk hkk]
    rw [hf]
    simp only [List.map_nil, cartesian, List.map_cons, List.mem_singleton]
    exact (fill_optional e.keys [] hopt).symm

theorem main_step_M3O {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (hc1 : Core1 (M2 (M3 M))) (ha : a ∈ M.acts) (h : TwoActO M a o k eo) {m : Nat} {s : State}
    {e : Ent} (he : M.ents[a.ent]? = some e) {i : Nat} (hi : i ∈ a.slots s)
    (hpc : parentCond M s (mainAct a) i e.baseOwners = true) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) :
    ∃ l, (l, s.put a.ent i r1) ∈ (M3 M).succ m s := by
  obtain ⟨jm, hjm⟩ := List.mem_iff_getElem?.mp (mainAct_mem ha h.other)
  obtain ⟨l, hl, -⟩ := (succ_core2a_label h3 jm).mpr ⟨mainAct a, hjm, e, he, i, hi,
    fun hd => by rcases h.kind with h' | h' <;> simp [mainAct, h'] at hd, e.baseOwners,
    main_owner_memO hc1 ha h he s, hpc, r1, hr1, rfl⟩
  exact ⟨l, hl⟩

/-- The child's part of a step that creates a child on an `.optional()` key: a create of it
unlinked. -/
theorem child_step_M3O {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (hc1 : Core1 (M2 (M3 M))) (ha : a ∈ M.acts) (h : TwoActO M a o k eo) (hne : a.ent ≠ o.ent)
    {m : Nat} {s : State} {i : Nat} {r1 : Row} {j : Nat} (hj : j ∈ (childAct a o).slots s)
    {r2 : Row}
    (hr2 : r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
      (s.row o.ent j)) :
    ∃ l, (l, (s.put a.ent i r1).put o.ent j r2) ∈ (M3 M).succ m (s.put a.ent i r1) := by
  have hchild := childAct_mem ha h.other
  obtain ⟨jc, hjc⟩ := List.mem_iff_getElem?.mp hchild
  have hrow : (s.put a.ent i r1).row (childAct a o).ent j = s.row o.ent j := by
    show (s.put a.ent i r1).row o.ent j = s.row o.ent j
    simp only [State.row, rows_put_ne hne]
  have hown : eo.baseOwners ∈ (paramAct (childAct a o)).ownerChoices eo (s.put a.ent i r1) := by
    have hcr' : (paramAct (childAct a o)).kind = .create := by simp [paramAct, childAct, h.okind]
    rw [ownerChoices_create hc1 (List.mem_map_of_mem hchild) hcr']
    have hf : eo.keys.filter (!·.optional) = [] := by
      rw [List.filter_eq_nil_iff]
      intro kk hkk
      simp [h.opt kk hkk]
    rw [hf]
    simp only [List.map_nil, cartesian, List.map_cons, List.mem_singleton]
    exact (fill_optional eo.keys [] h.opt).symm
  obtain ⟨l, hl, -⟩ := (succ_core2a_label (m := m) (s := s.put a.ent i r1)
    (t := (s.put a.ent i r1).put o.ent j r2) h3 jc).mpr ⟨childAct a o, hjc, eo, h.oent, j,
    by rw [slots_put_ne hne]; exact hj,
    fun hd => by simp [childAct, h.okind] at hd, eo.baseOwners, hown,
    parentCond_childAct _ _ o _ _ h.otherQ, r2, by rw [hrow]; exact hr2, rfl⟩
  exact ⟨l, hl⟩

/-- The built action of a step that creates a child on an `.optional()` key steps as the model
action: its parent's part, its child's part unlinked, then the move of the child's owner. -/
theorem two_act_stepO (hs : Split3 M T β) (hents : entsOk T = true) {a : Act} {o : Other}
    {b : Action} (ha : a ∈ M.acts) (hao : a.other = some o) (htwo : twoOk M a = true)
    (hok : o.kind = .create) (hmv : moves M a = true)
    (hb : b ∈ T.acts) (hn : b.name = a.name) (hbok : twoBOk M T a b = true) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  obtain ⟨k, eo, h⟩ := TwoActO.of hao htwo hok hmv
  have hkd : a.kind ≠ .delete := by rcases h.kind with h' | h' <;> rw [h'] <;> decide
  obtain ⟨pm, pc, htw⟩ : ∃ pm pc, twoParams M T a.ent o.ent b = some (pm, pc) := by
    cases htw' : twoParams M T a.ent o.ent b with
    | none => simp [twoBOk, hao, htw'] at hbok
    | some p => exact ⟨p.1, p.2, rfl⟩
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne', hps, hcase⟩ := twoParams_spec htw
  have hne : a.ent ≠ o.ent := fun heq => hne' (Option.some.inj (hpb.symm.trans (heq ▸ hcb)))
  obtain ⟨e, he⟩ : ∃ e, M.ents[a.ent]? = some e := by
    cases hx : M.ents[a.ent]? with
    | none => simp [bent, hx] at hpb
    | some e => exact ⟨e, rfl⟩
  obtain ⟨en, hen⟩ := ent_of_bent hpb
  obtain ⟨enc, henc⟩ := ent_of_bent hcb
  have hroles := hbok
  simp only [twoBOk, hao, htw, Bool.and_eq_true, beq_iff_eq] at hroles
  obtain ⟨⟨hrm, hrc⟩, -⟩ := hroles
  have hpm : b.params.getD pm ⟨0, .existing⟩ =
      ⟨pb, if a.kind = .create then .new else .existing⟩ := by
    rcases hcase with ⟨rfl, rfl, h0, -⟩ | ⟨rfl, rfl, -, h1⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ] at hrm ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  have hpc' : b.params.getD pc ⟨0, .existing⟩ = ⟨cb, .new⟩ := by
    rcases hcase with ⟨rfl, rfl, -, h1⟩ | ⟨rfl, rfl, h0, -⟩ <;>
      simp only [hps, List.getD_cons_zero, List.getD_cons_succ, hok] at hrc ⊢ <;>
      cases p0 <;> cases p1 <;> simp_all
  obtain ⟨ov, k', hov, hlk, hmove, hunv, hemp, hnext, heff⟩ := twoBOk_moves hao htw hbok hmv
  rw [h.link] at hlk; cases hlk
  rw [hpc', hpm] at hov
  have hovk : ∃ x c p, T.var? ov = some x ∧ x.kind = .owner c p := by
    obtain ⟨x, hx, hxk⟩ := ownerVar_spec hov; exact ⟨x, _, _, hx, hxk⟩
  -- The two parts are actions of the split.
  have hmf : M.acts.find? (·.name == b.name) = some a := by
    rw [hn]; exact find?_name (name := (·.name)) hs.mnames ha
  have hsplit : splitB M T b = [mainB a b pm, childB M a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB M a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB M a b pm pc).name from rfl,
    find?_name (name := (·.name)) hs.names hcB] at hfc
  cases hfc
  have hcase' : (pm = 0 ∧ pc = 1) ∨ (pm = 1 ∧ pc = 0) := by
    rcases hcase with ⟨h1, h2, -⟩ | ⟨h1, h2, -⟩ <;> simp [h1, h2]
  have hmps : (mainAct a).kind = .create → [] ∈ parentChoices e s := by
    intro hcr
    have hopt := h.keys hcr e he
    have hf : e.keys.filter (!·.optional) = [] := by
      rw [List.filter_eq_nil_iff]
      intro kk hkk
      simp [hopt kk hkk]
    simp [parentChoices, hf, cartesian]
  have hck : (childAct a o).kind = .create := by simp [childAct, h.okind]
  have hcps : ∀ s' : State, (childAct a o).kind = .create → [] ∈ parentChoices eo s' := by
    intro s' _
    have hf : eo.keys.filter (!·.optional) = [] := by
      rw [List.filter_eq_nil_iff]
      intro kk hkk
      simp [h.opt kk hkk]
    simp [parentChoices, hf, cartesian]
  have hcm : T.candidates (enc1 M T s) (b.params.getD pm ⟨0, .existing⟩) = a.slots s := by
    rw [hpm]
    exact candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := a) he hpb hen
  have hcc : T.candidates (enc1 M T s) (b.params.getD pc ⟨0, .existing⟩) =
      (childAct a o).slots s := by
    rw [hpc']
    have := candidates_row (M := M2 (M3 M)) (T := T3 M T) hs.base hI (a := childAct a o) h.oent
      hcb henc
    simp only [hck, ↓reduceIte] at this
    exact this
  have hom : ownersOf (mainAct a) e [] = e.baseOwners := ownersOf_mainO h he
  have hoc : ownersOf (childAct a o) eo [] = eo.baseOwners := by
    simp only [ownersOf, childAct, h.okind, ↓reduceIte]
    exact fill_optional eo.keys [] h.opt
  have hrow : ∀ x r1 y, (s.put a.ent x r1).row (childAct a o).ent y = s.row o.ent y := by
    intro x r1 y
    show (s.put a.ent x r1).row o.ent y = s.row o.ent y
    simp only [State.row, rows_put_ne hne]
  obtain ⟨key, hkey, hkp, -⟩ := h.key
  have hpbk : bent M T key.parent = some pb := by rw [hkp]; exact hpb
  have hunl : (b.guards.filter (isUnlink M a pc)) = [] := by
    have : (b.guards.filter (isUnlink M a pc)).isEmpty = true := by rw [hemp, h.okind]; rfl
    simpa using this
  -- The move of the owner is the assignment of its var.
  have hmoveE : ∀ x r1 y r2, x ∈ a.slots s → y ∈ (childAct a o).slots s →
      Inv1 M T β.intMax ((s.put a.ent x r1).put o.ent y r2) →
      setV (enc1 M T ((s.put a.ent x r1).put o.ent y r2)) ov y (moveVal T ov x) =
        enc1 M T ((s.put a.ent x r1).put o.ent y (moveRow r2 k x)) := by
    intro x r1 y r2 hx hy hI2
    have hm : ment M T cb = some o.ent := ment_of_bent hs.base.mnames hcb
    obtain ⟨hi0, hlen0, hrows0⟩ := hI2 cb enc o.ent eo henc hm h.oent
    have hyl0 : y < (s.rows o.ent).length := (Act.ex_of_mem_slots hy).1
    have hyl : y < (((s.put a.ent x r1).put o.ent y r2).rows o.ent).length := by
      rw [State.length_rows_put, State.length_rows_put]; exact hyl0
    have hy' : y < enc.slots := by rw [← hlen0]; exact hyl
    have hi1 : o.ent < (s.put a.ent x r1).length := by simpa [State.put] using hi0
    have hyl1 : y < ((s.put a.ent x r1).rows o.ent).length := by
      rw [State.length_rows_put]; exact hyl0
    have hr2 : ((s.put a.ent x r1).put o.ent y r2).row o.ent y = r2 :=
      State.row_put_same _ _ _ _ hi1 hyl1
    obtain ⟨-, hol, -⟩ := hrows0 _ (row_mem hyl)
    have hkl : k < (((s.put a.ent x r1).put o.ent y r2).row o.ent y).owners.length := by
      rw [hol]; exact (List.getElem?_eq_some_iff.mp hkey).1
    obtain ⟨xv, hxv, hdom, -⟩ := owner_cmp (M := M3 M) (T := T3 M T) hs.base hI2 h.oent hcb henc
      hkey hpbk hov hy'
    have hki : keyIdx M T eo pb = some k := keyIdx_of (M := M2 (M3 M)) (T := T3 M T)
      hs.base.core hs.base.mnames (List.mem_of_getElem? h.oent) hkey hpbk
    have := enc1_moveRow (M := M) (T := T) hs.base.tnames hm h.oent henc hy' hi0 hyl hkey hki hov
      hxv hdom (fun v xx hx hk => ownerVar_unique hs.base hov hx hk) hkl x
    rw [hr2, put_put_same] at this
    exact this.symm
  have hslot : ∀ y ∈ (childAct a o).slots s, y < enc.slots := by
    intro y hy
    have hm : ment M T cb = some o.ent := ment_of_bent hs.base.mnames hcb
    obtain ⟨-, hlen, -⟩ := hI cb enc o.ent eo henc hm h.oent
    rw [← hlen]; exact (Act.ex_of_mem_slots hy).1
  calc t ∈ stepOf T b (enc1 M T s)
      ↔ ∃ bd ∈ T.bindings (enc1 M T s) b.params,
          (fun x y => ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            ∃ t2 ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t2 =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t2 [y] [] g),
              t = setV t2 ov y (moveVal T ov x))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun hbd =>
          (two_step_bR hents hao htw hbok hmv hkd hmove hovk hnext heff bd _ t).trans ?_
        rw [hunl]
        simp [childBd, hmv]
    _ ↔ ∃ x ∈ a.slots s, ∃ y ∈ (childAct a o).slots s,
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            ∃ t2 ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t2 =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t2 [y] [] g),
              t = setV t2 ov y (moveVal T ov x) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase'
          ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            ∃ t2 ∈ (T.effects (childB M a b pm pc) [y] t1).filter (fun t2 =>
              (childB M a b pm pc).guards.all fun g => T.eval t1 t2 [y] [] g),
              t = setV t2 ov y (moveVal T ov x))).trans ?_
        simp only [hcm, hcc]
    _ ↔ ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
        simp only [succ2_splitO h3 ha h ja]
        constructor
        · rintro ⟨x, hx, y, hy, t1, ht1, t2, ht2, rfl⟩
          obtain ⟨hpcm, -, r1, hr1, rfl⟩ := (bind_step3 hs.base h3 hI hmain habm he (k := x)
            (ps := []) hx hmps (fun _ => rfl) t1).mp ht1
          rw [hom] at hpcm hr1
          obtain ⟨l1, hl1⟩ := main_step_M3O h3 hs.base.core ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨-, -, r2, hr2, rfl⟩ := (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y)
            (ps := []) (by rw [slots_put_ne hne]; exact hy)
            (hcps _) (fun _ => rfl) t2).mp ht2
          rw [hoc, hrow] at hr2
          obtain ⟨l2, hl2⟩ := child_step_M3O (i := x) (r1 := r1) h3 hs.base.core ha h hne hy hr2
          have hI2 := inv_succ2 hs.base h3 hI1 hl2
          exact ⟨_, ⟨e, he, x, hx, hpcm, r1, hr1, y, hy, r2, hr2, rfl⟩,
            hmoveE x r1 y r2 hx hy hI2⟩
        · rintro ⟨t0, ⟨e', he', x, hx, hpcm, r1, hr1, y, hy, r2, hr2, rfl⟩, rfl⟩
          rw [he] at he'; cases he'
          obtain ⟨l1, hl1⟩ := main_step_M3O h3 hs.base.core ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨l2, hl2⟩ := child_step_M3O (i := x) (r1 := r1) h3 hs.base.core ha h hne hy hr2
          have hI2 := inv_succ2 hs.base h3 hI1 hl2
          refine ⟨x, hx, y, hy, enc1 M T (s.put a.ent x r1), ?_,
            enc1 M T ((s.put a.ent x r1).put o.ent y r2), ?_, (hmoveE x r1 y r2 hx hy hI2).symm⟩
          · exact (bind_step3 hs.base h3 hI hmain habm he (k := x) (ps := []) hx
              hmps (fun _ => rfl) _).mpr
              ⟨by rw [hom]; exact hpcm, fun hd => absurd hd hkd, r1,
                by rw [hom]; exact hr1, rfl⟩
          · exact (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y) (ps := [])
              (by rw [slots_put_ne hne]; exact hy)
              (hcps _) (fun _ => rfl) _).mpr
              ⟨parentCond_childAct _ _ o _ _ h.otherQ,
                fun hd => by simp [childAct, h.okind] at hd, r2,
                by rw [hoc, hrow]; exact hr2, rfl⟩

/-! ## The theorem -/

/-- What `check3` gives, unpacked. -/
structure Check3 (M : Model) (T : TS) (β : Bounds) : Prop where
  split : Split3 M T β
  two : ∀ a ∈ M.acts, twoOk M a = true
  tnames : (T.acts.map (·.name)).Nodup' = true
  tnamed : ∀ b ∈ T.acts, ∃ a ∈ M.acts, a.name = b.name
  bok : ∀ a ∈ M.acts, ∃ b, T.acts.find? (·.name == a.name) = some b ∧ twoBOk M T a b = true

theorem Check3.of (h : check3 M T β = true) : Check3 M T β := by
  simp only [check3, Bool.and_eq_true, List.all_eq_true, List.any_eq_true, beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨htwo, hmn⟩, htn⟩, htnamed⟩, hbo⟩, h2⟩ := h
  obtain ⟨hc, h2a, hacts, -, hanames⟩ := check2_parts h2
  refine ⟨⟨hc, h2a, hacts, hanames, hmn⟩, htwo, htn, ?_, fun a ha => ?_⟩
  · intro b hb
    obtain ⟨a, ha, hn⟩ := htnamed b hb
    exact ⟨a, ha, hn⟩
  · have := hbo a ha
    split at this
    · exact ⟨_, by assumption, this⟩
    · cases this

theorem Check3.ents (h : Check3 M T β) : entsOk T = true := h.split.base.ents

theorem Check3.splits (h : Check3 M T β) : M.splits = [] := h.split.h2.splits

theorem Check3.pathFree (h : Check3 M T β) : M.pathFree = true := h.split.h2.pathFree

/-- A two-entity step of `Core₃ₐ` writes two entities. -/
theorem two_ne {a : Act} {o : Other} {b : Action} (hao : a.other = some o)
    (h : twoBOk M T a b = true) : a.ent ≠ o.ent := by
  cases htw : twoParams M T a.ent o.ent b with
  | none => simp [twoBOk, hao, htw] at h
  | some p =>
    obtain ⟨pb, cb, -, -, hpb, hcb, hne, -⟩ := twoParams_spec htw
    exact fun heq => hne (Option.some.inj (hpb.symm.trans (heq ▸ hcb)))

/-- The other row of a two-entity step of `Core₃ₐ` is created or updated. -/
theorem two_kind {a : Act} {o : Other} (hao : a.other = some o) (h : twoOk M a = true) :
    o.kind = .create ∨ o.kind = .update := by
  obtain ⟨-, -, -, -, -, -, -, -, ⟨-, hok, -⟩ | ⟨-, hou, -⟩ | ⟨-, hok, -⟩⟩ := twoOk_spec hao h
  · exact Or.inl hok
  · exact Or.inr hou
  · exact Or.inl hok

/-- What a reachable state of `M` keeps: `Core₁`'s invariant, and a list of rows per model
entity. -/
def Inv3 (M : Model) (T : TS) (β : Bounds) (s : State) : Prop :=
  Inv1 M T β.intMax s ∧ s.length = M.ents.length

/-- A step of `M3` keeps `Inv3`. -/
theorem Inv3.step (h : Check3 M T β) {s t : State} {l : Label} (hI : Inv3 M T β s)
    (hl : (l, t) ∈ (M3 M).succ β.intMax s) : Inv3 M T β t := by
  refine ⟨inv_succ2 h.split.base h.split.h2 hI.1 hl, ?_⟩
  obtain ⟨a, -, e, -, k, -, -, os, -, -, r, -, rfl⟩ :=
    (succ_core2a_label h.split.h2 l.act).mp ⟨l, hl, rfl⟩
  simpa [State.put] using hI.2

theorem mem_rows_put3 {s : State} {e i i' : Nat} {r r0 : Row} (h : r0 ∈ (s.put e i r).rows i') :
    r0 ∈ s.rows i' ∨ (r0 = r ∧ i' = e) := by
  unfold State.put State.rows at h
  by_cases hie : i' = e
  · subst hie
    by_cases hl : i' < s.length
    · simp only [List.getD_eq_getElem?_getD, List.getElem?_set_self hl, Option.getD_some] at h
      rcases List.mem_or_eq_of_mem_set h with h | h
      · left; simpa [State.rows, List.getD_eq_getElem?_getD] using h
      · right; exact ⟨h, rfl⟩
    · left; rw [List.set_eq_of_length_le (Nat.le_of_not_lt hl)] at h; exact h
  · left
    simpa [List.getD_eq_getElem?_getD, List.getElem?_set_ne (Ne.symm hie), State.rows] using h

/-- Moving the owner of a row that is not absent keeps `Inv3`. -/
theorem Inv3.move {s : State} (hI : Inv3 M T β s) {i j k x : Nat}
    (hex : (s.row i j).ex ≠ .absent) : Inv3 M T β (s.put i j (moveRow (s.row i j) k x)) := by
  refine ⟨?_, by simpa [State.put] using hI.2⟩
  intro bi en i' e hen hm he
  obtain ⟨hil, hlen, hrows⟩ := hI.1 bi en i' e hen hm he
  refine ⟨by simpa [State.put] using hil, by rw [State.length_rows_put]; exact hlen, ?_⟩
  intro r hr
  rcases mem_rows_put3 hr with hr | ⟨rfl, rfl⟩
  · exact hrows r hr
  · by_cases hj : j < (s.rows i').length
    · obtain ⟨hru, hol, hmand, henc, hpv, hnp, hab⟩ := hrows _ (row_mem hj)
      refine ⟨hru, by simp [moveRow, hol], fun ki key hkey hko => ?_, henc, hpv, hnp,
        fun ha => absurd ha hex⟩
      simp only [moveRow, List.getD_eq_getElem?_getD, List.getElem?_set]
      split
      · split
        · rfl
        · rename_i hki hl
          subst hki
          have := hmand _ key hkey hko
          simpa [List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt hl)] using this
      · have := hmand ki key hkey hko
        simpa [List.getD_eq_getElem?_getD] using this
    · have hrow : s.row i' j = { ex := .absent, vals := [] } := by
        simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt hj)]
      rw [hrow] at hex
      exact absurd rfl hex

/-- A reachable state of `M` keeps `Inv3`: the split model's steps keep it, and so does the move
of a child's owner. -/
theorem reach_inv3 (h : Check3 M T β) {s : State} (hs : (M.lts β).Reach s) : Inv3 M T β s := by
  have h3 := h.split.h2
  have hc1 := core1_M2 h.split.core
  induction hs with
  | @init s0 h0 =>
    have h0' : s0 ∈ (M3 M).inits β := by rw [inits_M3]; exact h0
    exact ⟨inv_init1 h.split.base hc1 (by rw [inits_M2]; exact h0'),
      length_reach2 h3 hc1 (LTS.Reach.init h0')⟩
  | @step s0 l t _ hst ih =>
    obtain ⟨a, hja, l', hl'⟩ := (mem_succ_at h.splits h.pathFree l.act).mp ⟨l, hst, rfl⟩
    have ha := List.mem_of_getElem? hja
    cases hao : a.other with
    | none =>
      obtain ⟨j', hj'⟩ := List.mem_iff_getElem?.mp (oneAct_mem ha hao)
      obtain ⟨l2, hl2⟩ := (branch_one hao l.act j' t).mp ⟨l', hl'⟩
      rw [← branch_M3 (M := M)] at hl2
      obtain ⟨l3, hl3, -⟩ := (mem_succ_at h3.splits h3.pathFree j').mpr ⟨a, hj', l2, hl2⟩
      exact ih.step h hl3
    | some o =>
      obtain ⟨b, -, hbok⟩ := h.bok a ha
      rw [branch_two hao] at hl'
      rcases two_kind hao (h.two a ha) with hok | hou
      · cases hmv : moves M a
        · obtain ⟨k, eo, htw⟩ := TwoAct.of hao (h.two a ha) hok hmv
          obtain ⟨e, he, i, hi, hpc, r1, hr1, j, hj, r2, hr2, rfl⟩ :=
            (succ2_split h3 ha htw (two_ne hao hbok) l.act t).mp ⟨l', hl'⟩
          obtain ⟨⟨l1, hl1⟩, ⟨l2, hl2⟩⟩ := two_steps_M3 h3 h.split.base.core ha htw
            (two_ne hao hbok) he hi hpc hr1 hj hr2
          exact (ih.step h hl1).step h hl2
        · obtain ⟨k, eo, htw⟩ := TwoActO.of hao (h.two a ha) hok hmv
          have hne := two_ne hao hbok
          obtain ⟨e, he, i, hi, hpc, r1, hr1, j, hj, r2, hr2, rfl⟩ :=
            (succ2_splitO h3 ha htw l.act t).mp ⟨l', hl'⟩
          obtain ⟨l1, hl1⟩ := main_step_M3O h3 h.split.base.core ha htw he hi hpc hr1
          obtain ⟨l2, hl2⟩ := child_step_M3O (i := i) (r1 := r1) h3 h.split.base.core ha htw hne
            hj hr2
          have hI2 := (ih.step h hl1).step h hl2
          obtain ⟨hjl, -⟩ := Act.ex_of_mem_slots hj
          have hjl' : j < ((s0.put a.ent i r1).rows o.ent).length := by
            rw [State.length_rows_put]; exact hjl
          have hi1 : o.ent < (s0.put a.ent i r1).length := State.lt_length_of_rows' hjl'
          have hrow : ((s0.put a.ent i r1).put o.ent j r2).row o.ent j = r2 :=
            State.row_put_same _ _ _ _ hi1 hjl'
          have hex : r2.ex ≠ .absent := by
            have hk : (paramAct (childAct a o)).kind = .create := by
              simp [paramAct, childAct, htw.okind]
            rw [((Act.post_shape hr2).1 hk).1]; decide
          have := hI2.move (i := o.ent) (j := j) (k := k) (x := i) (by rw [hrow]; exact hex)
          rwa [hrow, put_put_same] at this
      · rcases twoU_kind hao (h.two a ha) hou with hku | hkd | hkc
        · obtain ⟨k, eo, htw⟩ := TwoActU.of hao (h.two a ha) hou hku
          obtain ⟨e, he, i, hi, hpc, r1, hr1, j, hj, -, r2, hr2, rfl⟩ :=
            (succ2_splitU h3 ha htw l.act t).mp ⟨l', hl'⟩
          obtain ⟨l1, hl1⟩ := main_step_M3U h3 ha htw he hi hpc hr1
          obtain ⟨l2, hl2⟩ := child_step_M3U (i := i) (r1 := r1) h3 ha htw (two_ne hao hbok) hj hr2
          exact (ih.step h hl1).step h hl2
        · obtain ⟨k, eo, htw⟩ := TwoActD.of hao (h.two a ha) hou hkd
          obtain ⟨e, he, i, hi, hdo, hpc, r1, hr1, j, hj, -, r2, hr2, rfl⟩ :=
            (succ2_splitD h3 ha htw l.act t).mp ⟨l', hl'⟩
          obtain ⟨l1, hl1⟩ := main_step_M3D h3 ha htw he hi hdo hpc hr1
          obtain ⟨l2, hl2⟩ := child_step_M3D (i := i) (r1 := r1) h3 ha htw (two_ne hao hbok) hj hr2
          exact (ih.step h hl1).step h hl2
        · obtain ⟨k, eo, htw⟩ := TwoActR.of hao (h.two a ha) hou hkc
          have hne := two_ne hao hbok
          obtain ⟨e, he, i, hi, hpc, r1, hr1, j, hj, -, r2, hr2, rfl⟩ :=
            (succ2_splitR h3 ha htw l.act t).mp ⟨l', hl'⟩
          obtain ⟨l1, hl1⟩ := main_step_M3R h3 h.split.base.core ha htw he hi hpc hr1
          obtain ⟨l2, hl2⟩ := child_step_M3R (i := i) (r1 := r1) h3 ha htw hne hj hr2
          have hI2 := (ih.step h hl1).step h hl2
          obtain ⟨hjl, hjex⟩ := Act.ex_of_mem_slots hj
          have hjl' : j < ((s0.put a.ent i r1).rows o.ent).length := by
            rw [State.length_rows_put]; exact hjl
          have hi1 : o.ent < (s0.put a.ent i r1).length := State.lt_length_of_rows' hjl'
          have hrow : ((s0.put a.ent i r1).put o.ent j r2).row o.ent j = r2 :=
            State.row_put_same _ _ _ _ hi1 hjl'
          have hex : r2.ex ≠ .absent := by
            have hk : (paramAct (childAct a o)).kind = .update := by
              simp [paramAct, childAct, htw.okind]
            rw [((Act.post_shape hr2).2.1 hk).1]
            have : (s0.row o.ent j).ex = .present := by
              simpa [childAct, htw.okind] using hjex
            rw [this]; decide
          have := hI2.move (i := o.ent) (j := j) (k := k) (x := i) (by rw [hrow]; exact hex)
          rwa [hrow, put_put_same] at this

theorem inv_reach3 (h : Check3 M T β) {s : State} (hs : (M.lts β).Reach s) :
    Inv1 M T β.intMax s := (reach_inv3 h hs).1

/-- The step of the theorem for `Core₃ₐ`. -/
theorem succ_enc3 (h : Check3 M T β) {s : State} (hI : Inv1 M T β.intMax s) (n : String)
    (t : Built.State) :
    (∃ j b, T.acts[j]? = some b ∧ b.name = n ∧ (j, t) ∈ T.succ (enc1 M T s)) ↔
      ∃ l t0 a, (l, t0) ∈ M.succ β.intMax s ∧ M.acts[l.act]? = some a ∧ a.name = n ∧
        t = enc1 M T t0 := by
  -- The built action of a model action steps as it.
  have hact : ∀ {a : Act} {b : Action} {ja : Nat}, M.acts[ja]? = some a → b ∈ T.acts →
      T.acts.find? (·.name == a.name) = some b →
      (t ∈ stepOf T b (enc1 M T s) ↔
        ∃ t0, (∃ l, (l, t0) ∈ M.branch β.intMax s a ja) ∧ t = enc1 M T t0) := by
    intro a b ja hja hb hf
    have ha := List.mem_of_getElem? hja
    have hn : b.name = a.name := by simpa using List.find?_some hf
    cases hao : a.other with
    | none => exact one_act_step h.split ha hao hb hn hI ja t
    | some o =>
      obtain ⟨b', hf', hbok⟩ := h.bok a ha
      rw [hf] at hf'; cases hf'
      rw [branch_two hao]
      rcases two_kind hao (h.two a ha) with hok | hou
      · cases hmv : moves M a
        · exact two_act_step h.split h.ents ha hao (h.two a ha) hok hmv hb hn hbok hI ja t
        · exact two_act_stepO h.split h.ents ha hao (h.two a ha) hok hmv hb hn hbok hI ja t
      · rcases twoU_kind hao (h.two a ha) hou with hku | hkd | hkc
        · exact two_act_stepU h.split h.ents ha hao (h.two a ha) hou hku hb hn hbok hI ja t
        · exact two_act_stepD h.split h.ents ha hao (h.two a ha) hou hkd hb hn hbok hI ja t
        · exact two_act_stepR h.split h.ents ha hao (h.two a ha) hou hkc hb hn hbok hI ja t
  constructor
  · rintro ⟨j, b, hb, rfl, hj⟩
    obtain ⟨b', hb', ht⟩ := (mem_succ_iff _ j t).mp hj
    rw [hb] at hb'; cases hb'
    have hbm := List.mem_of_getElem? hb
    obtain ⟨a, ha, han⟩ := h.tnamed b hbm
    obtain ⟨ja, hja⟩ := List.mem_iff_getElem?.mp ha
    have hf : T.acts.find? (·.name == a.name) = some b := by
      rw [han]; exact find?_name (name := (·.name)) h.tnames hbm
    obtain ⟨t0, ⟨l, hl⟩, rfl⟩ := (hact hja hbm hf).mp ht
    obtain ⟨l', hl', hla⟩ := (mem_succ_at h.splits h.pathFree ja).mpr ⟨a, hja, l, hl⟩
    exact ⟨l', t0, a, hl', hla ▸ hja, han, rfl⟩
  · rintro ⟨l, t0, a, hl, hla, rfl, rfl⟩
    obtain ⟨a', hja, l', hl'⟩ := (mem_succ_at h.splits h.pathFree l.act).mp ⟨l, hl, rfl⟩
    rw [hla] at hja; cases hja
    obtain ⟨b, hf, -⟩ := h.bok a (List.mem_of_getElem? hla)
    have hbm := List.mem_of_find?_eq_some hf
    have hbn : b.name = a.name := by simpa using List.find?_some hf
    obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp hbm
    exact ⟨j, b, hj, hbn, (mem_succ_iff _ j _).mpr
      ⟨b, hj, (hact hla hbm hf).mpr ⟨t0, ⟨l', hl'⟩, rfl⟩⟩⟩

/-- The soundness of the local check of `Core₃ₐ`: if `check3 M T β` holds, the built system's
reachable states are the encodings `enc1` of the model's, and from each, the built steps by the
action of a name are the encodings of the model's steps by the action of that name. -/
theorem check3_sound (h : check3 M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) := by
  have hc := Check3.of h
  have hinit : ∀ t, t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = enc1 M T s := by
    intro t
    have := inits_enc1_of hc.split.base (core1_M2 hc.split.core) t
    rw [inits_M2, inits_M3] at this
    exact this
  have hstep : ∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0 := by
    intro s hs n t
    simp only [builtLts, namedLts]
    rw [succ_enc3 hc (inv_reach3 hc hs) n t]
    constructor
    · rintro ⟨l, t0, a, hl, ha, hn, rfl⟩
      exact ⟨t0, ⟨l, a, hl, ha, hn⟩, rfl⟩
    · rintro ⟨t0, ⟨l, a, hl, ha, hn⟩, rfl⟩
      exact ⟨l, t0, a, hl, ha, hn, rfl⟩
  refine ⟨fun t => ⟨fun h => ?_, fun ⟨s, hs, ht⟩ => ?_⟩, hstep⟩
  · induction h with
    | init h =>
      obtain ⟨s, hs, rfl⟩ := (hinit _).mp h
      exact ⟨s, LTS.Reach.init hs, rfl⟩
    | step _ hst ih =>
      obtain ⟨s, hs, rfl⟩ := ih
      obtain ⟨t0, ⟨l, -, hl, -⟩, rfl⟩ := (hstep s hs _ _).mp hst
      exact ⟨t0, LTS.Reach.step hs (show (M.lts β).step s l t0 from hl), rfl⟩
  · subst ht
    induction hs with
    | init h => exact LTS.Reach.init ((hinit _).mpr ⟨_, h, rfl⟩)
    | @step s0 l t0 hs hst ih =>
      obtain ⟨a, ha, -⟩ := (mem_succ_at hc.splits hc.pathFree l.act).mp ⟨l, hst, rfl⟩
      exact LTS.Reach.step (ih ⟨s0, hs, rfl⟩)
        ((hstep s0 hs a.name _).mpr ⟨t0, ⟨l, a, hst, ha, rfl⟩, rfl⟩)

/-- The local check of `Core₃ₐ` makes `enc1` an isomorphism of the reachable graphs:
`check3_sound`, and `enc1` is one to one on the model's reachable states, which keep `Core₁`'s
invariant and a list of rows per entity (`Deep.reach_inv3`). -/
theorem check3_iso (h : check3 M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) ∧
    (∀ s s', (M.lts β).Reach s → (M.lts β).Reach s' → enc1 M T s = enc1 M T s' → s = s') := by
  have hc := Check3.of h
  have hc1 := core1_M2 hc.split.core
  refine ⟨(check3_sound h).1, (check3_sound h).2, fun s s' hs hs' heq => ?_⟩
  exact enc1_inj (M := M2 (M3 M)) hc.split.base (inv_reach3 hc hs) (inv_reach3 hc hs')
    (reach_inv3 hc hs).2 (reach_inv3 hc hs').2 heq

end RdraIsh.Deep
