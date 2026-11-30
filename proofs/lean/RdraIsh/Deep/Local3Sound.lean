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

/-- The first of the two steps of `M3` a two-entity step of `Core₃ₐ` takes. -/
theorem main_step_M3 {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (ha : a ∈ M.acts) (h : TwoAct M a o k eo) {m : Nat} {s : State} {e : Ent}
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

/-- The built action of a two-entity action of `Core₃ₐ` steps as the model action: under each
binding, as its parent's part and then its child's, each a binding of an action of `M3`. -/
theorem two_act_step (hs : Split3 M T β) (hents : entsOk T = true) {a : Act} {o : Other}
    {b : Action} (ha : a ∈ M.acts) (hao : a.other = some o) (htwo : twoOk M a = true)
    (hb : b ∈ T.acts) (hn : b.name = a.name) (hbok : twoBOk M T a b = true) {s : State}
    (hI : Inv1 M T β.intMax s) (ja : Nat) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ2 β.intMax s a ja o) ∧ t = enc1 M T t0 := by
  have h3 := hs.h2
  obtain ⟨k, eo, h⟩ := TwoAct.of hao htwo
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
  have hmk : (mainAct a).kind ≠ .create := by simp [mainAct, h.kind]
  have hck : (childAct a o).kind = .create := by simp [childAct, h.okind]
  -- The bindings: the parent's present slots and the child's lowest absent one.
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
        exact exists_congr fun bd => and_congr_right fun _ =>
          two_step (twoStep_of hents hao htw hbok bd _) t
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
            (ps := []) hx (fun hcr => absurd hcr hmk) (fun _ => rfl) t1).mp ht1
          rw [hom] at hpcm hr1
          obtain ⟨l1, hl1⟩ := main_step_M3 h3 ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          obtain ⟨-, -, r2, hr2, rfl⟩ := (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y)
            (ps := [x]) (by rw [slots_put_ne hne]; exact hy)
            (fun _ => (parentChoices_two h _ x).mpr (present_after_main h3 ha h hx hr1))
            (fun hcr => absurd hck hcr) t).mp ht
          rw [hoc, hrow] at hr2
          exact ⟨_, ⟨e, he, x, hx, hpcm, r1, hr1, y, hy, r2, hr2, rfl⟩, rfl⟩
        · rintro ⟨t0, ⟨e', he', x, hx, hpcm, r1, hr1, y, hy, r2, hr2, rfl⟩, rfl⟩
          rw [he] at he'; cases he'
          obtain ⟨l1, hl1⟩ := main_step_M3 h3 ha h he hx hpcm hr1
          have hI1 : Inv1 M T β.intMax (s.put a.ent x r1) := inv_succ2 hs.base h3 hI hl1
          refine ⟨x, hx, y, hy, enc1 M T (s.put a.ent x r1), ?_, ?_⟩
          · exact (bind_step3 hs.base h3 hI hmain habm he (k := x) (ps := []) hx
              (fun hcr => absurd hcr hmk) (fun _ => rfl) _).mpr
              ⟨by rw [hom]; exact hpcm, fun hd => absurd hd (by simp [mainAct, h.kind]), r1,
                by rw [hom]; exact hr1, rfl⟩
          · exact (bind_step3 hs.base h3 hI1 hchild habc h.oent (k := y) (ps := [x])
              (by rw [slots_put_ne hne]; exact hy)
              (fun _ => (parentChoices_two h _ x).mpr (present_after_main h3 ha h hx hr1))
              (fun hcr => absurd hck hcr) _).mpr
              ⟨by simp [parentCond, otherCond, quantCond, childAct],
                fun hd => absurd hd (by simp [childAct, h.okind]), r2,
                by rw [hoc, hrow]; exact hr2, rfl⟩

end RdraIsh.Deep
