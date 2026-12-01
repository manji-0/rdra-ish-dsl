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
    (h3.copies (mainAct a) hmain) r1).mp hr1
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
    obtain ⟨a', ha', l', hl'⟩ := (mem_succ_at h3.splits j').mp ⟨l, hl, hla⟩
    rw [hj'] at ha'; cases ha'
    rw [branch_M3] at hl'
    exact ⟨_, (branch_one hao j' ja _).mp ⟨l', hl'⟩, rfl⟩
  · rintro ⟨t0, hl, rfl⟩
    obtain ⟨l, hl⟩ := (branch_one hao ja j' _).mp hl
    rw [← branch_M3 (M := M)] at hl
    obtain ⟨l', hl', hla⟩ := (mem_succ_at h3.splits j').mpr ⟨a, hj', l, hl⟩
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
  trace_state
  obtain ⟨⟨⟨⟨-, hl⟩, -⟩, -⟩, -⟩ := hbok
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
    (hbok : twoBOk M T a b = true) (hkd : a.kind ≠ .delete) (hmv : moves a = false) (bd : List Nat) (S t : Built.State) :
    t ∈ (T.effects b bd S).filter (fun t => b.guards.all fun g => T.eval S t bd [] g) ↔
      ((b.guards.filter (linkG pm pc)).all fun g => T.eval S t bd [] g) = true ∧
      ∃ t1 ∈ (T.effects (mainB a b pm) [bd.getD pm 0] S).filter (fun t1 =>
          (mainB a b pm).guards.all fun g => T.eval S t1 [bd.getD pm 0] [] g),
        t ∈ (T.effects (childB a b pm pc) (childBd o bd pm pc) t1).filter (fun t =>
          (childB a b pm pc).guards.all fun g => T.eval t1 t (childBd o bd pm pc) [] g) := by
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
    (hbok : twoBOk M T a b = true) (hkd : a.kind = .delete) (hmv : moves a = false) (bd : List Nat) (S t : Built.State) :
    t ∈ (T.effects b bd S).filter (fun t => b.guards.all fun g => T.eval S t bd [] g) ↔
      ((b.guards.filter (linkG pm pc)).all fun g => T.eval S t bd [] g) = true ∧
      ∃ t1 ∈ (T.effects (mainB a b pm) [bd.getD pm 0] S).filter (fun t1 =>
          (mainB a b pm).guards.all fun g => T.eval S t1 [bd.getD pm 0] [] g),
        t ∈ (T.effects (childB a b pm pc) (childBd o bd pm pc) t1).filter (fun t =>
          (childB a b pm pc).guards.all fun g => T.eval t1 t (childBd o bd pm pc) [] g) := by
  obtain ⟨pb, cb, p0, p1, -, -, -, -, hcase⟩ := twoParams_spec htw
  have hpmc : pm ≠ pc := by rcases hcase with ⟨rfl, rfl, -⟩ | ⟨rfl, rfl, -⟩ <;> decide
  have h2 := two_step_del (twoStepD_of hents hao htw hbok hkd bd S) t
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
    (hok : o.kind = .create)
    (hb : b ∈ T.acts) (hn : b.name = a.name) (hbok : twoBOk M T a b = true) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  obtain ⟨k, eo, h⟩ := TwoAct.of hao htwo hok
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
  have hsplit : splitB M T b = [mainB a b pm, childB a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB a b pm pc).name from rfl,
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
            t ∈ (T.effects (childB a b pm pc) [y, x] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y, x] [] g))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun _ =>
          (two_step_b hents hao htw hbok h.kind_ne (by simp [moves, hao, h.okind]) bd _ t).trans ?_
        rw [(twoBOk_links hao htw hbok).1 (Or.inl hok)]
        simp [childBd, hok]
    _ ↔ ∃ x ∈ a.slots s, ∃ y ∈ (childAct a o).slots s,
          ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB a b pm pc) [y, x] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y, x] [] g) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase' ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB a b pm pc) [y, x] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y, x] [] g))).trans ?_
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
  have hsplit : splitB M T b = [mainB a b pm, childB a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB a b pm pc).name from rfl,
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
            t ∈ (T.effects (childB a b pm pc) [y] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun hbd =>
          (two_step_b hents hao htw hbok (by rw [h.kind]; decide) (by simp [moves, h.kind]) bd _ t).trans ?_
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
            t ∈ (T.effects (childB a b pm pc) [y] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y] [] g) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase'
          ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => ((s.row o.ent y).owners.getD k none == some x) = true ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB a b pm pc) [y] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))).trans ?_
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
  have hsplit : splitB M T b = [mainB a b pm, childB a b pm pc] := by
    simp [splitB, hmf, hao, htw]
  have hmB : mainB a b pm ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hcB : childB a b pm pc ∈ (T3 M T).acts :=
    List.mem_flatMap.mpr ⟨b, hb, by rw [hsplit]; simp⟩
  have hmain := mainAct_mem ha hao
  have hchild := childAct_mem ha hao
  obtain ⟨bm, hfm, habm⟩ := hs.acts _ hmain
  rw [show (mainAct a).name = (mainB a b pm).name from rfl,
    find?_name (name := (·.name)) hs.names hmB] at hfm
  cases hfm
  obtain ⟨bc, hfc, habc⟩ := hs.acts _ hchild
  rw [show (childAct a o).name = (childB a b pm pc).name from rfl,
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
            t ∈ (T.effects (childB a b pm pc) [y] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))
          (bd.getD pm 0) (bd.getD pc 0) := by
        simp only [stepOf, List.mem_flatMap]
        refine exists_congr fun bd => and_congr_right fun hbd =>
          (two_step_b_del hents hao htw hbok h.kind (by simp [moves, h.kind]) bd _ t).trans ?_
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
            t ∈ (T.effects (childB a b pm pc) [y] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y] [] g) := by
        refine (exists_bindings_two (S := enc1 M T s) (pm := pm) (pc := pc) hps hcase'
          ⟨0, .existing⟩ ⟨0, .existing⟩
          (fun x y => ((s.row o.ent y).owners.getD k none == some x) = true ∧
            ∃ t1 ∈ (T.effects (mainB a b pm) [x] (enc1 M T s)).filter (fun t1 =>
              (mainB a b pm).guards.all fun g => T.eval (enc1 M T s) t1 [x] [] g),
            t ∈ (T.effects (childB a b pm pc) [y] t1).filter (fun t =>
              (childB a b pm pc).guards.all fun g => T.eval t1 t [y] [] g))).trans ?_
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
  obtain ⟨-, -, -, -, -, -, -, -, ⟨-, hok, -⟩ | ⟨-, hou, -⟩⟩ := twoOk_spec hao h
  · exact Or.inl hok
  · exact Or.inr hou

/-- A reachable state of `M` is one of `M3`. -/
theorem reach_M3 (h : Check3 M T β) {s : State} (hs : (M.lts β).Reach s) :
    ((M3 M).lts β).Reach s := by
  have h3 := h.split.h2
  induction hs with
  | @init s0 h0 => exact LTS.Reach.init (show s0 ∈ (M3 M).inits β by rw [inits_M3]; exact h0)
  | @step s0 l t _ hst ih =>
    obtain ⟨a, hja, l', hl'⟩ := (mem_succ_at h.splits l.act).mp ⟨l, hst, rfl⟩
    have ha := List.mem_of_getElem? hja
    cases hao : a.other with
    | none =>
      obtain ⟨j', hj'⟩ := List.mem_iff_getElem?.mp (oneAct_mem ha hao)
      obtain ⟨l2, hl2⟩ := (branch_one hao l.act j' t).mp ⟨l', hl'⟩
      rw [← branch_M3 (M := M)] at hl2
      obtain ⟨l3, hl3, -⟩ := (mem_succ_at h3.splits j').mpr ⟨a, hj', l2, hl2⟩
      exact LTS.Reach.step ih (show ((M3 M).lts β).step s0 l3 t from hl3)
    | some o =>
      obtain ⟨b, -, hbok⟩ := h.bok a ha
      rw [branch_two hao] at hl'
      rcases two_kind hao (h.two a ha) with hok | hou
      · obtain ⟨k, eo, htw⟩ := TwoAct.of hao (h.two a ha) hok
        obtain ⟨e, he, i, hi, hpc, r1, hr1, j, hj, r2, hr2, rfl⟩ :=
          (succ2_split h3 ha htw (two_ne hao hbok) l.act t).mp ⟨l', hl'⟩
        obtain ⟨⟨l1, hl1⟩, ⟨l2, hl2⟩⟩ := two_steps_M3 h3 h.split.base.core ha htw
          (two_ne hao hbok) he hi hpc hr1 hj hr2
        exact LTS.Reach.step (LTS.Reach.step ih (show ((M3 M).lts β).step s0 l1 _ from hl1))
          (show ((M3 M).lts β).step _ l2 _ from hl2)
      · rcases twoU_kind hao (h.two a ha) hou with hku | hkd
        · obtain ⟨k, eo, htw⟩ := TwoActU.of hao (h.two a ha) hou hku
          obtain ⟨e, he, i, hi, hpc, r1, hr1, j, hj, -, r2, hr2, rfl⟩ :=
            (succ2_splitU h3 ha htw l.act t).mp ⟨l', hl'⟩
          obtain ⟨l1, hl1⟩ := main_step_M3U h3 ha htw he hi hpc hr1
          obtain ⟨l2, hl2⟩ := child_step_M3U (i := i) (r1 := r1) h3 ha htw (two_ne hao hbok) hj hr2
          exact LTS.Reach.step (LTS.Reach.step ih (show ((M3 M).lts β).step s0 l1 _ from hl1))
            (show ((M3 M).lts β).step _ l2 _ from hl2)
        · obtain ⟨k, eo, htw⟩ := TwoActD.of hao (h.two a ha) hou hkd
          obtain ⟨e, he, i, hi, hdo, hpc, r1, hr1, j, hj, -, r2, hr2, rfl⟩ :=
            (succ2_splitD h3 ha htw l.act t).mp ⟨l', hl'⟩
          obtain ⟨l1, hl1⟩ := main_step_M3D h3 ha htw he hi hdo hpc hr1
          obtain ⟨l2, hl2⟩ := child_step_M3D (i := i) (r1 := r1) h3 ha htw (two_ne hao hbok) hj hr2
          exact LTS.Reach.step (LTS.Reach.step ih (show ((M3 M).lts β).step s0 l1 _ from hl1))
            (show ((M3 M).lts β).step _ l2 _ from hl2)

theorem inv_reach3 (h : Check3 M T β) {s : State} (hs : (M.lts β).Reach s) :
    Inv1 M T β.intMax s := by
  have hinv0 : ∀ s ∈ (M3 M).inits β, Inv1 (M3 M) (T3 M T) β.intMax s := by
    intro s hs
    exact inv_init1 h.split.base (core1_M2 h.split.core) (by rw [inits_M2]; exact hs)
  exact inv_reach2 h.split.base h.split.h2 hinv0 (reach_M3 h hs)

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
      · exact two_act_step h.split h.ents ha hao (h.two a ha) hok hb hn hbok hI ja t
      · rcases twoU_kind hao (h.two a ha) hou with hku | hkd
        · exact two_act_stepU h.split h.ents ha hao (h.two a ha) hou hku hb hn hbok hI ja t
        · exact two_act_stepD h.split h.ents ha hao (h.two a ha) hou hkd hb hn hbok hI ja t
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
    obtain ⟨l', hl', hla⟩ := (mem_succ_at h.splits ja).mpr ⟨a, hja, l, hl⟩
    exact ⟨l', t0, a, hl', hla ▸ hja, han, rfl⟩
  · rintro ⟨l, t0, a, hl, hla, rfl, rfl⟩
    obtain ⟨a', hja, l', hl'⟩ := (mem_succ_at h.splits l.act).mp ⟨l, hl, rfl⟩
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
      obtain ⟨a, ha, -⟩ := (mem_succ_at hc.splits l.act).mp ⟨l, hst, rfl⟩
      exact LTS.Reach.step (ih ⟨s0, hs, rfl⟩)
        ((hstep s0 hs a.name _).mpr ⟨t0, ⟨l, a, hst, ha, rfl⟩, rfl⟩)

/-- The local check of `Core₃ₐ` makes `enc1` an isomorphism of the reachable graphs:
`check3_sound`, and `enc1` is one to one on the model's reachable states, which are the split
model's (`Deep.reach_M3`). -/
theorem check3_iso (h : check3 M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) ∧
    (∀ s s', (M.lts β).Reach s → (M.lts β).Reach s' → enc1 M T s = enc1 M T s' → s = s') := by
  have hc := Check3.of h
  have hc1 := core1_M2 hc.split.core
  refine ⟨(check3_sound h).1, (check3_sound h).2, fun s s' hs hs' heq => ?_⟩
  exact enc1_inj (M := M2 (M3 M)) hc.split.base (inv_reach3 hc hs) (inv_reach3 hc hs')
    (length_reach2 hc.split.h2 hc1 (reach_M3 hc hs))
    (length_reach2 hc.split.h2 hc1 (reach_M3 hc hs')) heq

end RdraIsh.Deep
