import RdraIsh.Deep.Local2Quant
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₂ₐ` is sound

docs/design/lean-deep-compile.md, "Core₂". A model of `Core₂ₐ` without its reads of other rows
and its quantifiers (`M2`) and its built actions without the guards for them (`dropPR`) pass
what `Core₁`'s step lemmas read of the check (`base_of_check2`, `Deep/Local2Rows.lean`). Those
reads and quantifiers read the pre-state, and the built guards read it alike (`other_guards`,
`quant_guards`); so the steps of `M` and `T` are those without them, where they hold
(`succ_core2a_label`, `succ_enc2`, `check2_sound`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-! ## One action with a condition on its binding -/

theorem mem_filter_andQ {α : Type} {L : List α} {p : α → Bool} {Q : Bool} {t : α} :
    t ∈ L.filter (fun t => p t && Q) ↔ Q = true ∧ t ∈ L.filter p := by
  simp only [List.mem_filter, Bool.and_eq_true]
  exact ⟨fun ⟨h1, h2, h3⟩ => ⟨h3, h1, h2⟩, fun ⟨h3, h1, h2⟩ => ⟨h1, h2, h3⟩⟩

/-- The owners a binding of params `ps` past the row gives the row of action `a`. -/
def ownersOf (a : Act) (e : Ent) (ps : List Nat) : List (Option Nat) :=
  if a.kind = .create then fillOwners e.keys ps else e.baseOwners

/-- `act_step1`, with a condition on the binding: `Q` on the built side, `Qm` on the slot and
the owners on the model side, the two equal on every binding the step admits. -/
theorem act_step1Q {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} (ha : a ∈ M.acts) {b : Built.Action}
    (hab : actOk1 M T β.intMax a b = true) (Q : Built.State → List Nat → Bool)
    (Qm : Nat → List (Option Nat) → Bool)
    (hQ : ∀ e, M.ents[a.ent]? = some e → ∀ k ∈ a.slots s, ∀ ps,
      (a.kind = .create → ps ∈ parentChoices e s) → (a.kind ≠ .create → ps = []) →
      ∀ t, Q t (k :: ps) = Qm k (ownersOf a e ps))
    (t : Built.State) :
    t ∈ (T.bindings (enc1 M T s) b.params).flatMap (fun bd =>
        (T.effects b bd (enc1 M T s)).filter fun t =>
          (b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) && Q t bd) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ a.ownerChoices e s,
        Qm k os = true ∧ ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have hab' := hab
  unfold actOk1 at hab'
  cases he : M.ents[a.ent]? with
  | none => simp [he] at hab'
  | some e =>
  cases hbi : bent M T a.ent with
  | none => simp [he, hbi] at hab'
  | some bi =>
  obtain ⟨en, hen⟩ := ent_of_bent hbi
  simp only [he, hbi, Bool.and_eq_true] at hab'
  obtain ⟨hkey, hrow⟩ := hab'
  -- The params: the row's, then one parent per mandatory key on a create.
  have hloc : Built.Action.local T bi a.kind (strip T b) = true := by
    have hm := ment_of_bent hc.mnames hbi
    unfold actOk at hrow
    simp only [he, hbi, hen, Bool.and_eq_true] at hrow
    exact hrow.1
  have hb := rowLocal_of_local hloc
  obtain ⟨p0, P, hbp, hp0⟩ : ∃ p0 P, b.params = p0 :: P ∧
      p0 = ⟨bi, if a.kind = .create then .new else .existing⟩ := by
    have := hb.params
    cases hbp : b.params with
    | nil => simp [strip, hbp] at this
    | cons p0 P =>
      simp only [strip, hbp, List.take_succ_cons, List.take_zero, List.cons.injEq,
        and_true] at this
      exact ⟨p0, P, rfl, this⟩
  subst hp0
  rw [hbp]
  simp only [TS.bindings, List.foldr_cons]
  rw [show List.foldr (fun p acc => (T.candidates (enc1 M T s) p).flatMap fun k => acc.map (k :: ·)) [[]] P
      = T.bindings (enc1 M T s) P from rfl, candidates_row hc hI he hbi hen,
    bindings_cartesian]
  simp only [List.mem_flatMap, List.mem_map]
  have hstep : ∀ k (hk : k ∈ a.slots s) ps (hc1 : a.kind = .create → ps ∈ parentChoices e s)
      (hc2 : a.kind ≠ .create → ps = []),
      t ∈ (T.effects b (k :: ps) (enc1 M T s)).filter (fun t =>
          (b.guards.all fun g => T.eval (enc1 M T s) t (k :: ps) [] g) && Q t (k :: ps)) ↔
        Qm k (ownersOf a e ps) = true ∧ (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
          ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) (ownersOf a e ps) (s.row a.ent k),
            t = enc1 M T (s.put a.ent k r) := by
    intro k hk ps hc1 hc2
    rw [List.filter_congr (q := fun t =>
      (b.guards.all fun g => T.eval (enc1 M T s) t (k :: ps) [] g) && Qm k (ownersOf a e ps))
      (fun t _ => by rw [hQ e he k hk ps hc1 hc2 t])]
    exact mem_filter_andQ.trans (and_congr_right fun _ =>
      bind_step1 hc hI ha hab he hbi hen (k := k) hk ps
        (fun h => (cartesian_length (hc1 h)).trans (by simp)) hc2 t)
  by_cases hcr : a.kind = .create
  · obtain ⟨hplen, ⟨l, hl, hpar, -⟩, -⟩ := keyOk_create hkey hcr
    obtain ⟨hll, hlj⟩ := mapM_some hl
    -- The parent params bind the parents' present slots, in key order.
    have hPc : P.map (T.candidates (enc1 M T s)) =
        (e.keys.filter (!·.optional)).map fun key => s.presentSlots key.parent := by
      have hPl : P.length = (e.keys.filter (!·.optional)).length := by
        simpa [hbp] using hplen
      apply List.ext_getElem (by simp [hPl])
      intro j h1 h2
      simp only [List.getElem_map]
      have hjm : j < (e.keys.filter (!·.optional)).length := by simpa using h2
      have := hlj j (by simpa using hjm)
      simp only [List.getElem_zipIdx, Option.bind_eq_some_iff, Option.map_eq_some_iff] at this
      obtain ⟨pbj, hpbj, ovj, -, heq⟩ := this
      have hpj := hpar (l[j]'(by simpa [hll] using hjm)) (List.getElem_mem _)
      rw [← heq] at hpj
      simp only [hbp, List.getElem?_cons_succ, Nat.zero_add] at hpj
      have hPj : P[j]'(by simpa using h1) = ⟨pbj, .parent⟩ :=
        Option.some.inj ((List.getElem?_eq_getElem _).symm.trans hpj)
      rw [hPj]
      have hkm := List.getElem_mem hjm
      simp only [List.mem_filter] at hkm
      have hip : (e.keys.filter (!·.optional))[j].parent < M.ents.length :=
        hc.core.parentLt e (List.mem_of_getElem? he) _ hkm.1
      exact candidates_parent hc hI hpbj hip
    simp only [Option.some.injEq, exists_eq_left']
    rw [hPc, ownerChoices_create hc.core ha hcr]
    simp only [List.mem_map]
    have hown : ∀ ps, ownersOf a e ps = fillOwners e.keys ps := fun ps => by simp [ownersOf, hcr]
    constructor
    · rintro ⟨_, ⟨k, hk, ps, hps, rfl⟩, ht⟩
      obtain ⟨hq, hd, r, hr, rfl⟩ := (hstep k hk ps (fun _ => hps) (fun h => absurd hcr h)).mp ht
      rw [hown] at hq hr
      exact ⟨k, hk, hd, _, ⟨ps, hps, rfl⟩, hq, r, hr, rfl⟩
    · rintro ⟨k, hk, hd, os, ⟨ps, hps, rfl⟩, hq, r, hr, rfl⟩
      exact ⟨_, ⟨k, hk, ps, hps, rfl⟩, (hstep k hk ps (fun _ => hps) (fun h => absurd hcr h)).mpr
        ⟨by rw [hown]; exact hq, hd, r, by rw [hown]; exact hr, rfl⟩⟩
  · obtain ⟨hP, -⟩ := keyOk_other hkey hcr
    have hP0 : P = [] := by
      cases P with
      | nil => rfl
      | cons q Q => simp [hbp, List.zipIdx_cons] at hP
    subst hP0
    simp only [List.map_nil, cartesian, List.mem_singleton, exists_eq_left,
      Option.some.injEq, exists_eq_left']
    have hoc : a.ownerChoices e s = [e.baseOwners] := by
      simp [Act.ownerChoices, hcr]
    rw [hoc]
    simp only [List.mem_singleton, exists_eq_left]
    have hown : ownersOf a e [] = e.baseOwners := by simp [ownersOf, hcr]
    constructor
    · rintro ⟨_, ⟨k, hk, rfl⟩, ht⟩
      obtain ⟨hq, hd, r, hr, rfl⟩ := (hstep k hk [] (fun h => absurd h hcr) (fun _ => rfl)).mp ht
      rw [hown] at hq hr
      exact ⟨k, hk, hd, hq, r, hr, rfl⟩
    · rintro ⟨k, hk, hd, hq, r, hr, rfl⟩
      exact ⟨_, ⟨k, hk, rfl⟩, (hstep k hk [] (fun h => absurd h hcr) (fun _ => rfl)).mpr
        ⟨by rw [hown]; exact hq, hd, r, by rw [hown]; exact hr, rfl⟩⟩

/-! ## The model's steps in `Core₂ₐ` -/

theorem all_partition {α : Type} (p f : α → Bool) (l : List α) :
    l.all f = ((l.filter p).all f && (l.filter (fun x => !p x)).all f) := by
  induction l with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.all_cons, List.filter_cons, ih]
    cases hp : p x <;> cases hf : f x <;> simp [hp, hf, Bool.and_comm, Bool.and_left_comm]

/-- The row a guard of action `a` reads at slot `k`, as far as its reads of other rows see it: a
create's new row, whose owners are `os`, or the row at the slot. -/
def nowOf (a : Act) (s : State) (k : Nat) (os : List (Option Nat)) : Row :=
  if a.kind = .create then { ex := .present, vals := [], owners := os } else s.row a.ent k

/-- The reads of other rows of action `a` at slot `k` of its entity hold, the row taking owners
`os` if `a` creates it. -/
def otherCond (M : Model) (s : State) (a : Act) (k : Nat) (os : List (Option Nat)) : Bool :=
  (a.guard.filter fun rd => !(rd.place == .param)).all (M.readHolds s a.ent k (nowOf a s k os) none)

/-- The quantifiers of the param reads of action `a` at slot `k` hold, on the pre-state `s`. -/
def quantCond (s : State) (a : Act) (k : Nat) (now : Row) : Bool :=
  (a.guard.filter (·.place == .param)).all fun rd =>
    rd.quants.all fun q => q.count.ok (s.linkedCount q k now)

/-- What a guard of action `a` reads past its row, at slot `k` with owners `os`: its reads of
other rows and the quantifiers of its param reads. -/
def parentCond (M : Model) (s : State) (a : Act) (k : Nat) (os : List (Option Nat)) : Bool :=
  otherCond M s a k os && quantCond s a k (nowOf a s k os)

/-- A param read holds iff its body does and its quantifiers do. -/
theorem param_split {M : Model} {s : State} {ent k : Nat} {now : Row} :
    ∀ {l : List Read}, (∀ rd ∈ l, rd.place = .param) →
      l.all (M.readHolds s ent k now none) =
        ((l.map fun rd => { rd with quants := [] }).all (M.readHolds s ent k now none) &&
          l.all fun rd => rd.quants.all fun q => q.count.ok (s.linkedCount q k now))
  | [], _ => rfl
  | rd :: l, h => by
    have hp := h rd (List.mem_cons_self ..)
    rw [List.all_cons, List.map_cons, List.all_cons, List.all_cons,
      param_split fun r hr => h r (List.mem_cons_of_mem _ hr)]
    simp only [Model.readHolds, hp, List.all_nil, Bool.and_true]
    cases Expr.eval now rd.body <;> cases (rd.quants.all fun q => q.count.ok (s.linkedCount q k now)) <;>
      simp

/-- A count linked down from the row, or to every row, does not read the row. -/
theorem linkedCount_row {s : State} {q : Quant} {k : Nat} {r r' : Row}
    (h : ∀ kk, q.linked ≠ .up kk) : s.linkedCount q k r = s.linkedCount q k r' := by
  unfold State.linkedCount
  cases hq : q.linked with
  | up kk => exact absurd hq (h kk)
  | _ => rfl

theorem all_congr_mem {α : Type} {f g : α → Bool} :
    ∀ {l : List α}, (∀ x ∈ l, f x = g x) → l.all f = l.all g
  | [], _ => rfl
  | x :: l, h => by
    simp only [List.all_cons, h x (List.mem_cons_self ..),
      all_congr_mem fun y hy => h y (List.mem_cons_of_mem _ hy)]

/-- A read of another row reads of the step's row its owners alone. -/
theorem readHolds_owners {M : Model} {s : State} {ent slot : Nat} {now now' : Row}
    {o : Option (Nat × Row)} {rd : Read} (hp : rd.place ≠ .param) (h : now.owners = now'.owners) :
    M.readHolds s ent slot now o rd = M.readHolds s ent slot now' o rd := by
  cases hpl : rd.place <;> simp_all [Model.readHolds]

/-- The model's successors are those without the reads of other rows, where those reads hold:
on a create, read with the owners it takes. -/
theorem post_split {M : Model} {s : State} {a : Act}
    (hup : ∀ rd ∈ a.guard, ∀ q ∈ rd.quants, ∀ kk, q.linked ≠ .up kk) {m : Nat} {e : Ent} {k : Nat}
    {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} :
    a.post m e (M.guardHolds s a.ent k none) pv os (s.row a.ent k) =
      if parentCond M s a k os then (paramAct a).post m e (M.guardHolds s a.ent k none) pv os
        (s.row a.ent k) else [] := by
  have hsplit : ∀ now, ((a.kind = .create ∧ now.owners = os) ∨
        (a.kind ≠ .create ∧ now = s.row a.ent k)) →
      M.guardHolds s a.ent k none now a.guard =
        (M.guardHolds s a.ent k none now (paramAct a).guard && parentCond M s a k os) := by
    intro now hn
    have hq : quantCond s a k now = quantCond s a k (nowOf a s k os) := by
      unfold quantCond
      apply all_congr_mem
      intro rd hrd
      apply all_congr_mem
      intro q hq
      rw [linkedCount_row (hup rd (List.mem_filter.mp hrd).1 q hq)]
    have ho : (a.guard.filter fun rd => !(rd.place == .param)).all
          (M.readHolds s a.ent k now none) = otherCond M s a k os := by
      apply all_congr_mem
      intro rd hrd
      simp only [List.mem_filter, Bool.not_eq_true', beq_eq_false_iff_ne, ne_eq] at hrd
      rcases hn with ⟨hc, ho⟩ | ⟨hc, rfl⟩
      · exact readHolds_owners hrd.2 (by simp [nowOf, hc, ho])
      · simp [nowOf, hc]
    simp only [Model.guardHolds, parentCond, paramAct]
    rw [all_partition (fun rd : Read => rd.place == .param),
      param_split (fun rd hrd => by simpa using (List.mem_filter.mp hrd).2), ho, ← hq]
    simp only [quantCond, Bool.and_assoc, Bool.and_comm (otherCond M s a k os)]
  cases hkd : a.kind with
  | delete =>
    simp only [Act.post, hkd, paramAct] at hsplit ⊢
    rw [hsplit _ (Or.inr ⟨by simp, rfl⟩)]
    cases parentCond M s a k os <;> simp
  | update =>
    simp only [Act.post, hkd, paramAct, reduceCtorEq, ↓reduceIte] at hsplit ⊢
    split
    · rename_i hpc
      apply filterMap_congr'
      intro pick _
      simp only [hsplit _ (Or.inr ⟨by simp, rfl⟩), hpc, Bool.and_true]
    · rename_i hpc
      simp only [Bool.not_eq_true] at hpc
      apply List.eq_nil_of_length_eq_zero
      rw [List.length_eq_zero_iff, List.filterMap_eq_nil_iff]
      intro pick _
      simp [hsplit _ (Or.inr ⟨by simp, rfl⟩), hpc]
  | create =>
    have hs' : ∀ now : Row, now.owners = os →
        M.guardHolds s a.ent k none now a.guard =
          (M.guardHolds s a.ent k none now (paramAct a).guard && parentCond M s a k os) :=
      fun now h => hsplit now (Or.inl ⟨hkd, h⟩)
    simp only [paramAct] at hs'
    simp only [Act.post, hkd, paramAct, ↓reduceIte]
    by_cases hpc : parentCond M s a k os = true
    · simp only [hpc, ↓reduceIte, hs', Bool.and_true]
    · simp only [Bool.not_eq_true] at hpc
      simp only [hpc, Bool.false_eq_true, ↓reduceIte]
      apply List.eq_nil_of_length_eq_zero
      rw [List.length_eq_zero_iff, List.filterMap_eq_nil_iff]
      intro pick _
      simp [hs', hpc]

/-- What `Model.core2a` gives, unpacked. -/
structure Core2a (M : Model) : Prop where
  splits : M.splits = []
  other : ∀ a ∈ M.acts, a.other = none
  copies : ∀ a ∈ M.acts, ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none
  choiceGuards : ∀ a ∈ M.acts, ∀ w ∈ a.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g →
    ∀ rd ∈ g, rd.place = .param ∧ rd.quants = []
  reads : ∀ a ∈ M.acts, ∀ rd ∈ a.guard, rd.place ≠ .param → rd.quants = []
  ups : ∀ a ∈ M.acts, ∀ rd ∈ a.guard, ∀ q ∈ rd.quants, ∀ kk, q.linked ≠ .up kk
  places : ∀ a ∈ M.acts, ∀ rd ∈ a.guard, rd.place = .param ∨ isParentPlace rd.place = true ∨
    isChildPlace rd.place = true ∨ isFreePlace rd.place = true
  createParents : ∀ a ∈ M.acts, a.kind = .create → ∀ rd ∈ a.guard, ∀ ki, rd.place = .parent ki →
    ∃ key, M.ents[a.ent]?.bind (·.keys[ki]?) = some key ∧ key.optional = false

theorem Core2a.of (h : M.core2a = true) : Core2a M := by
  simp only [Model.core2a, Bool.and_eq_true, List.all_eq_true, List.isEmpty_iff,
    Option.isNone_iff_eq_none] at h
  obtain ⟨⟨⟨⟨hs, -⟩, -⟩, -⟩, ha⟩ := h
  refine ⟨hs, fun a hm => (ha a hm).1.1, fun a hm w hw c hc => ((ha a hm).2 w hw c hc).1,
    fun a hm w hw c hc g hg rd hrd => ?_, fun a hm rd hrd hnp => ?_, fun a hm rd hrd q hq kk => ?_,
    fun a hm rd hrd => ?_, fun a hm hcr rd hrd ki hki => ?_⟩
  · have := ((ha a hm).2 w hw c hc).2
    rw [hg] at this
    simp only [Option.all_some, List.all_eq_true, Bool.and_eq_true, beq_iff_eq,
      List.isEmpty_iff] at this
    exact this rd hrd
  · have h1 := ((ha a hm).1.2 rd hrd).1
    cases hp : rd.place <;> simp_all
  · have h1 := ((ha a hm).1.2 rd hrd).1
    cases hp : rd.place <;> simp only [hp, List.all_eq_true] at h1
    all_goals first
      | (have := h1 q hq
         intro hu
         simp [hu] at this; done)
      | (simp at h1; simp [h1] at hq)
  · have h2 := ((ha a hm).1.2 rd hrd).2
    cases hp : rd.place <;> simp_all [isParentPlace, isChildPlace, isFreePlace]
  · have h2 := ((ha a hm).1.2 rd hrd).2
    rw [hki] at h2
    simp only [hcr, bne_self_eq_false, Bool.false_or] at h2
    split at h2
    · rename_i key hkey
      exact ⟨key, hkey, by simpa using h2⟩
    · cases h2

/-- Without a read of the parent on key `ki`, an action binds that parent as it did. -/
theorem readsParent_paramAct {a : Act} {ki : Nat} (h : ∀ rd ∈ a.guard, rd.place ≠ .parent ki) :
    (paramAct a).readsParent ki = a.readsParent ki := by
  have hg : ∀ g : List Read, (∀ rd ∈ g, rd.place ≠ .parent ki) →
      g.any (·.place == .parent ki) = false := by
    intro g hg
    rw [List.any_eq_false]
    intro rd hrd hp
    exact hg rd hrd (by simpa using hp)
  simp only [Act.readsParent, paramAct]
  rw [hg _ h, hg _ fun rd hrd => by
    obtain ⟨r0, hr0, rfl⟩ := List.mem_map.mp hrd
    exact h r0 (List.mem_filter.mp hr0).1]

/-- Lemma S1 of `Core₂ₐ`: a successor by action `j` is one of the action without its reads of
other rows, at a slot and with owners where those reads hold. -/
theorem succ_core2a_label {M : Model} (hc : Core2a M) {m : Nat} {s t : State} (j : Nat) :
    (∃ l, (l, t) ∈ M.succ m s ∧ l.act = j) ↔
      ∃ a, M.acts[j]? = some a ∧ ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
        ∃ os ∈ (paramAct a).ownerChoices e s, parentCond M s a k os = true ∧
        ∃ r ∈ (paramAct a).post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = s.put a.ent k r := by
  have hguards : ∀ a ∈ M.acts, ∀ g ∈ Act.guards (paramAct a), ∀ rd ∈ g,
      rd.place = .param ∧ rd.quants = [] := by
    intro a ha g hg rd hrd
    simp only [Act.guards, paramAct, List.mem_cons, List.mem_flatMap, List.mem_filterMap] at hg
    rcases hg with rfl | ⟨w, hw, c, hc', hcg⟩
    · simp only [List.mem_map, List.mem_filter, beq_iff_eq] at hrd
      obtain ⟨r0, ⟨-, hp0⟩, rfl⟩ := hrd
      exact ⟨hp0, rfl⟩
    · exact hc.choiceGuards a ha w hw c hc' g hcg rd hrd
  have hpost : ∀ a ∈ M.acts, ∀ e (k : Nat) os,
      a.post m e (M.guardHolds s a.ent k none) (M.parentVal s a.ent) os (s.row a.ent k) =
        if parentCond M s a k os then
          (paramAct a).post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k) else [] := by
    intro a ha e k os
    have hrow : (paramAct a).post m e (M.guardHolds s a.ent k none) (M.parentVal s a.ent) os
        (s.row a.ent k) = (paramAct a).post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k) := by
      rw [post_congr (h2 := rowHolds) fun x g hg => guardHolds_row M s a.ent k x (hguards a ha g hg),
        post_parent_congr (a := paramAct a) (hc.copies a ha)]
    rw [post_split (hc.ups a ha), ← hrow]
  have hoc : ∀ a ∈ M.acts, ∀ e, M.ents[a.ent]? = some e →
      (paramAct a).ownerChoices e s = a.ownerChoices e s := by
    intro a ha e he
    by_cases hcr : a.kind = .create
    · have hrp : ∀ k ki, (k, ki) ∈ e.keys.zipIdx → k.optional = true →
          (paramAct a).readsParent ki = a.readsParent ki := by
        intro k ki hm hopt
        apply readsParent_paramAct
        intro rd hrd hpl
        obtain ⟨key, hkey, hko⟩ := hc.createParents a ha hcr rd hrd ki hpl
        have hk : e.keys[ki]? = some k := List.mem_zipIdx_iff_getElem?.mp hm
        simp only [he, Option.bind_some, hk, Option.some.injEq] at hkey
        subst hkey
        simp [hko] at hopt
      unfold Act.ownerChoices
      simp only [hcr, show (paramAct a).kind = .create from hcr, ↓reduceIte]
      congr 1
      apply List.map_congr_left
      rintro ⟨k, ki⟩ hm
      cases hopt : k.optional
      · simp
      · simp [hrp k ki hm hopt]
    · simp [Act.ownerChoices, paramAct, hcr]
  constructor
  · rintro ⟨l, h, rfl⟩
    have hsa : (l, t) ∈ M.succActs m s := by
      unfold Model.succ at h
      rw [hc.splits] at h
      simpa using h
    rcases Model.mem_succActs hsa with ⟨a, e, k, os, r, ha, -, he, hk, hr, rfl, hdel, hos, hj⟩ |
        ⟨a, o, -, -, -, -, -, -, -, -, ha, ho, -⟩
    · rw [hpost a ha e k os] at hr
      split at hr
      · rename_i hpc
        exact ⟨a, hj, e, he, k, hk, hdel, os, (hoc a ha e he) ▸ hos, hpc, r, hr, rfl⟩
      · simp at hr
    · rw [hc.other a ha] at ho; cases ho
  · rintro ⟨a, hj, e, he, k, hk, hdel, os, hos, hpc, r, hr, rfl⟩
    have ha := List.mem_of_getElem? hj
    refine ⟨{ act := j, slot := k }, ?_, rfl⟩
    unfold Model.succ
    rw [hc.splits]
    simp only [List.zipIdx_nil, List.flatMap_nil, List.append_nil]
    unfold Model.succActs
    simp only [List.mem_flatMap]
    refine ⟨(a, j), List.mem_zipIdx_iff_getElem?.mpr hj, ?_⟩
    simp only [hc.other a ha, he, List.mem_flatMap]
    refine ⟨k, hk, ?_⟩
    have hok : (a.kind = .delete && !M.deleteOk s a.ent k) = false := by
      cases hkd : a.kind <;> simp_all
    simp only [hok, Bool.false_eq_true, ite_false, List.mem_flatMap, List.mem_map]
    refine ⟨os, (hoc a ha e he) ▸ hos, r, ?_, rfl⟩
    rw [hpost a ha e k os, hpc]
    exact hr

/-! ## The guards on other rows of a `Core₂ₐ` action -/

/-- The guards of a built action that read other rows hold on `enc1 s` at a binding the step
admits iff the model action's reads of other rows hold there. -/
theorem other_guards {M : Model} {β : Bounds} (hc : Base1 (M2 M) T β) (h2 : Core2a M)
    {s : State} (hI : Inv1 M T β.intMax s) {a : Act} (ha : a ∈ M.acts) {e : Ent} {bi : Nat}
    {en : Built.Ent} (he : M.ents[a.ent]? = some e) (hbi : bent M T a.ent = some bi)
    (hen : T.ent? bi = some en) {b : Action} (hpo : parentOk M T β.intMax a e bi b = true)
    (hco : childReadsOk M T β.intMax a b = true) (hfo : freeReadsOk M T β.intMax a b = true)
    (hcp : createParentOk M T β.intMax a e b = true)
    {k : Nat} (hkl : k < (s.rows a.ent).length) {ps : List Nat}
    (hc1 : a.kind = .create → ps ∈ parentChoices e s) (t : Built.State) :
    ((b.guards.filter isOtherRead).all fun g => T.eval (enc1 M T s) t (k :: ps) [] g) =
      otherCond M s a k (ownersOf a e ps) := by
  simp only [parentOk, Bool.and_eq_true, beq_iff_eq, List.all_eq_true, List.any_eq_true] at hpo
  obtain ⟨⟨-, hreads⟩, hgot⟩ := hpo
  simp only [childReadsOk, Bool.and_eq_true, beq_iff_eq, List.all_eq_true, List.any_eq_true] at hco
  obtain ⟨⟨-, hcreads⟩, hcgot⟩ := hco
  simp only [freeReadsOk, Bool.and_eq_true, beq_iff_eq, List.all_eq_true, List.any_eq_true] at hfo
  obtain ⟨⟨-, hfreads⟩, hfgot⟩ := hfo
  simp only [createParentOk, Bool.and_eq_true, beq_iff_eq, List.all_eq_true,
    List.any_eq_true] at hcp
  obtain ⟨⟨-, hpreads⟩, hpgot⟩ := hcp
  have hbd : (k :: ps).getD 0 0 = k := rfl
  -- The row the model's reads see: on a create, the new row with the bound parents as owners.
  have hnow : a.kind = .create → (nowOf a s k (ownersOf a e ps)).owners = fillOwners e.keys ps := by
    intro hcr; simp [nowOf, ownersOf, hcr]
  have hupd : a.kind ≠ .create → nowOf a s k (ownersOf a e ps) = s.row a.ent k := by
    intro hcr; simp [nowOf, hcr]
  -- One model read of a parent, with its built guard.
  have hpar : ∀ rd ∈ a.guard, ∀ ki, rd.place = .parent ki → ∀ g ∈ b.guards,
      (a.kind = .create → readsCreateParentAs M T β.intMax e rd g = true) →
      (a.kind ≠ .create → ∃ x, isParentRead g = some x ∧ readsParentAs M T β.intMax e bi rd x = true) →
      T.eval (enc1 M T s) t (k :: ps) [] g =
        M.readHolds s a.ent k (nowOf a s k (ownersOf a e ps)) none rd := by
    intro rd hrd ki hki g _ h1 h2'
    by_cases hcr : a.kind = .create
    · exact create_parent_eval hc hI he hki (h2.reads a ha rd hrd (by simp [hki])) (h1 hcr)
        (hc1 hcr) t (hnow hcr)
    · obtain ⟨⟨pb, ov, rest⟩, hgx, hm⟩ := h2' hcr
      rw [hupd hcr]
      exact parent_read_eval hc hI he hbi hen hkl hki (h2.reads a ha rd hrd (by simp [hki])) hgx hm
        t _ hbd
  rw [Bool.eq_iff_iff]
  simp only [otherCond, List.all_eq_true, List.mem_filter]
  constructor
  · intro hg rd ⟨hrd, hnp⟩
    have hq := h2.reads a ha rd hrd (by simpa using hnp)
    rcases h2.places a ha rd hrd with hp | hp | hp | hp
    · simp [hp] at hnp
    · obtain ⟨ki, hki⟩ : ∃ ki, rd.place = .parent ki := by
        cases hpl : rd.place <;> simp_all [isParentPlace]
      by_cases hcr : a.kind = .create
      · obtain ⟨g, hgm, hm⟩ := hpreads rd (by simp [hcr, hrd, hp])
        obtain ⟨hgm, hg1⟩ := List.mem_filter.mp hgm
        rw [← hpar rd hrd ki hki g hgm (fun _ => hm) (fun h => absurd hcr h)]
        exact hg g ⟨hgm, by simp [isOtherRead, hg1]⟩
      · obtain ⟨x, hx, hm⟩ := hreads rd (by simp [hcr, hrd, hp])
        obtain ⟨g, hgm, hgx⟩ := List.mem_filterMap.mp hx
        rw [← hpar rd hrd ki hki g hgm (fun h => absurd h hcr) (fun _ => ⟨x, hgx, hm⟩)]
        exact hg g ⟨hgm, by simp [isOtherRead, hgx]⟩
    · obtain ⟨x, hx, hm⟩ := hcreads rd (List.mem_filter.mpr ⟨hrd, hp⟩)
      obtain ⟨g, hgm, hgx⟩ := List.mem_filterMap.mp hx
      obtain ⟨c, ki, hki⟩ := place_of_readsChildAs hm
      obtain ⟨cb, ov, rest⟩ := x
      rw [← child_read_eval hc hI hki hq hgx hm t _ hbd]
      exact hg g ⟨hgm, by simp [isOtherRead, hgx]⟩
    · obtain ⟨x, hx, hm⟩ := hfreads rd (List.mem_filter.mpr ⟨hrd, hp⟩)
      obtain ⟨g, hgm, hgx⟩ := List.mem_filterMap.mp hx
      obtain ⟨c, hki⟩ := place_of_readsFreeAs hm
      obtain ⟨fb, rest⟩ := x
      rw [← free_read_eval hc hI hki hq hgx hm t _]
      exact hg g ⟨hgm, by simp [isOtherRead, hgx]⟩
  · intro hr g ⟨hgm, hpr⟩
    simp only [isOtherRead, Bool.or_eq_true] at hpr
    rcases hpr with ((hpr | hpr) | hpr) | hpr
    · obtain ⟨x, hgx⟩ := Option.isSome_iff_exists.mp hpr
      obtain ⟨rd, hrdm, hm⟩ := hgot x (List.mem_filterMap.mpr ⟨g, hgm, hgx⟩)
      have hcr : a.kind ≠ .create := fun hcr => by simp [hcr] at hrdm
      simp only [hcr, ↓reduceIte, List.mem_filter] at hrdm
      obtain ⟨ki, hki⟩ := place_of_readsParentAs hm
      rw [hpar rd hrdm.1 ki hki g hgm (fun h => absurd h hcr) (fun _ => ⟨x, hgx, hm⟩)]
      exact hr rd ⟨hrdm.1, by simp [hki]⟩
    · obtain ⟨x, hgx⟩ := Option.isSome_iff_exists.mp hpr
      obtain ⟨rd, hrdm, hm⟩ := hcgot x (List.mem_filterMap.mpr ⟨g, hgm, hgx⟩)
      obtain ⟨hrd, -⟩ := List.mem_filter.mp hrdm
      obtain ⟨c, ki, hki⟩ := place_of_readsChildAs hm
      obtain ⟨cb, ov, rest⟩ := x
      rw [child_read_eval hc hI hki (h2.reads a ha rd hrd (by simp [hki])) hgx hm t _ hbd]
      exact hr rd ⟨hrd, by simp [hki]⟩
    · obtain ⟨x, hgx⟩ := Option.isSome_iff_exists.mp hpr
      obtain ⟨rd, hrdm, hm⟩ := hfgot x (List.mem_filterMap.mpr ⟨g, hgm, hgx⟩)
      obtain ⟨hrd, -⟩ := List.mem_filter.mp hrdm
      obtain ⟨c, hki⟩ := place_of_readsFreeAs hm
      obtain ⟨fb, rest⟩ := x
      rw [free_read_eval hc hI hki (h2.reads a ha rd hrd (by simp [hki])) hgx hm t _]
      exact hr rd ⟨hrd, by simp [hki]⟩
    · obtain ⟨rd, hrdm, hm⟩ := hpgot g (List.mem_filter.mpr ⟨hgm, hpr⟩)
      have hcr : a.kind = .create := Classical.byContradiction fun hcr => by simp [hcr] at hrdm
      simp only [hcr, ↓reduceIte, List.mem_filter] at hrdm
      obtain ⟨ki, hki⟩ := place_of_readsCreateParentAs hm
      rw [hpar rd hrdm.1 ki hki g hgm (fun _ => hm) (fun h => absurd hcr h)]
      exact hr rd ⟨hrdm.1, by simp [hki]⟩

/-- The quantifiers of a built action's param reads hold on `enc1 s` at slot `k` iff the model
action's do. -/
theorem quant_guards {M : Model} {β : Bounds} (hc : Base1 (M2 M) T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} {b : Action} (hqo : quantsOk M T β.intMax a b = true)
    (t : Built.State) (bd : List Nat) {k : Nat} (hbd : bd.getD 0 0 = k) (now : Row) :
    (((b.guards.filter fun g => !isOtherRead g).flatMap Built.Pred.split2).all fun g =>
        T.eval (enc1 M T s) t bd [] g) = quantCond s a k now := by
  simp only [quantsOk, Bool.and_eq_true, beq_iff_eq, List.all_eq_true, List.any_eq_true] at hqo
  obtain ⟨⟨-, hreads⟩, hgot⟩ := hqo
  rw [Bool.eq_iff_iff]
  simp only [quantCond, List.all_eq_true]
  constructor
  · intro hg rd hrd q hq
    obtain ⟨g, hgm, hm⟩ := hreads q (List.mem_flatMap.mpr ⟨rd, hrd, hq⟩)
    rw [← quant_eval hc hI hm t bd hbd now]
    exact hg g hgm
  · intro hr g hgm
    obtain ⟨q, hqm, hm⟩ := hgot g hgm
    obtain ⟨rd, hrd, hq⟩ := List.mem_flatMap.mp hqm
    rw [quant_eval hc hI hm t bd hbd now]
    exact hr rd hrd q hq

theorem all_attach' {α : Type} (l : List α) (f : α → Bool) :
    (l.attach.all fun x => f x.val) = l.all f := by
  show l.attach.all (f ∘ Subtype.val) = _
  rw [← List.all_map, List.attach_map_subtype_val]

/-- A guard holds iff its part without quantifiers and its quantifiers do. -/
theorem eval_split (S t : Built.State) (P B : List Nat) (g : Built.Pred) :
    T.eval S t P B g =
      (T.eval S t P B (Built.Pred.split1 g) && (Built.Pred.split2 g).all (T.eval S t P B)) := by
  cases g with
  | and ps =>
    simp only [Built.Pred.split1, Built.Pred.split2, TS.eval, all_attach']
    rw [all_partition (fun p => !isQuantPred p) _ ps]
    simp only [Bool.not_not]
  | _ => simp [Built.Pred.split1, Built.Pred.split2]

theorem all_split (S t : Built.State) (P B : List Nat) :
    ∀ (l : List Built.Pred), l.all (T.eval S t P B) =
      ((l.map Built.Pred.split1).all (T.eval S t P B) &&
        (l.flatMap Built.Pred.split2).all (T.eval S t P B))
  | [] => rfl
  | g :: l => by
    rw [List.all_cons, eval_split S t P B g, all_split S t P B l, List.map_cons, List.all_cons,
      List.flatMap_cons, List.all_append]
    cases T.eval S t P B (Built.Pred.split1 g) <;>
      cases (Built.Pred.split2 g).all (T.eval S t P B) <;> simp

/-! ## The theorem for `Core₂ₐ` -/

theorem actOk1_of_actOk2 {m : Nat} {a : Act} {b : Action} (h : actOk2 M T m a b = true) :
    actOk1 (M2 M) T m (paramAct a) (dropPR b) = true := by
  unfold actOk2 at h
  unfold actOk1
  show (match (M2 M).ents[a.ent]?, bent (M2 M) T a.ent with
    | some e, some bi => keyOk (M2 M) T (paramAct a) e bi (dropPR b) &&
        actOk (M2 M) T m (paramAct a) (strip T (dropPR b))
    | _, _ => false) = true
  simp only [keyOk_M2, keyOk_paramAct, keyOk_dropPR, actOk_M2, strip_dropPR]
  show (match M.ents[a.ent]?, bent M T a.ent with
    | some e, some bi => keyOk M T a e bi b && actOk M T m (paramAct a) (strip2 T b)
    | _, _ => false) = true
  cases he : M.ents[a.ent]? with
  | none => simp [he] at h
  | some e =>
    cases hb : bent M T a.ent with
    | none => simp [he, hb] at h
    | some bi =>
      simp only [he, hb, Bool.and_eq_true] at h ⊢
      exact ⟨h.1.1.1.1.1.1, h.2⟩

theorem deleteOk_M2 : (M2 M).deleteOk = M.deleteOk := rfl

theorem bindings_head {S : Built.State} {p : Param} {ps : List Param} {bd : List Nat}
    (h : bd ∈ T.bindings S (p :: ps)) : ∃ k ∈ T.candidates S p, bd.getD 0 0 = k := by
  simp only [TS.bindings, List.foldr_cons, List.mem_flatMap, List.mem_map] at h
  obtain ⟨k, hk, rest, -, rfl⟩ := h
  exact ⟨k, hk, rfl⟩

theorem candidates_lt {S : Built.State} {p : Param} {en : Built.Ent} (hen : T.ent? p.ent = some en)
    {k : Nat} (hk : k ∈ T.candidates S p) : k < en.slots := by
  simp only [TS.candidates, hen] at hk
  split at hk
  · exact List.mem_range.mp (List.mem_filter.mp (List.mem_of_mem_take hk)).1
  · exact List.mem_range.mp hk
  · exact List.mem_range.mp (List.mem_filter.mp hk).1

theorem effects_dropPR (b : Action) (bd : List Nat) (S : Built.State) :
    T.effects (dropPR b) bd S = T.effects b bd S := rfl

/-- The step of the theorem for `Core₂ₐ`. -/
theorem succ_enc2 (hc : Base1 (M2 M) T β) (h2 : Core2a M)
    (hacts : ∀ a ∈ M.acts, ∃ b, T.acts.find? (·.name == a.name) = some b ∧
      actOk2 M T β.intMax a b = true)
    (hnamed : ∀ b ∈ T.acts, ∃ a ∈ M.acts, a.name = b.name)
    (hanames : (T.acts.map (·.name)).Nodup' = true)
    {s : State} (hI : Inv1 M T β.intMax s) (t : Built.State) (n : String) :
    (∃ j b, T.acts[j]? = some b ∧ b.name = n ∧ (j, t) ∈ T.succ (enc1 M T s)) ↔
      ∃ l t0 a, (l, t0) ∈ M.succ β.intMax s ∧ M.acts[l.act]? = some a ∧ a.name = n ∧
        t = enc1 M T t0 := by
  -- One built action and its model action.
  have hact : ∀ {a : Act} {b : Action}, a ∈ M.acts → actOk2 M T β.intMax a b = true →
      (t ∈ (T.bindings (enc1 M T s) b.params).flatMap (fun bd =>
        (T.effects b bd (enc1 M T s)).filter fun t =>
          b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) ↔
       ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ (paramAct a).ownerChoices e s,
        parentCond M s a k os = true ∧
        ∃ r ∈ (paramAct a).post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r)) := by
    intro a b ha hab
    have hab1 := actOk1_of_actOk2 hab
    have hpa : paramAct a ∈ (M2 M).acts := List.mem_map.mpr ⟨a, ha, rfl⟩
    have hab' := hab
    unfold actOk2 at hab'
    obtain ⟨e, he⟩ : ∃ e, M.ents[a.ent]? = some e := by
      cases h : M.ents[a.ent]? with
      | none => simp [h] at hab'
      | some e => exact ⟨e, rfl⟩
    obtain ⟨bi, hbi⟩ : ∃ bi, bent M T a.ent = some bi := by
      cases h : bent M T a.ent with
      | none => simp [he, h] at hab'
      | some bi => exact ⟨bi, rfl⟩
    obtain ⟨en, hen⟩ := ent_of_bent hbi
    simp only [he, hbi, Bool.and_eq_true] at hab'
    obtain ⟨⟨⟨⟨⟨⟨-, hpo⟩, hco⟩, hfo⟩, hcp⟩, hqo⟩, -⟩ := hab'
    have hq := act_step1Q (M := M2 M) hc hI hpa hab1
      (fun t bd => ((b.guards.filter isOtherRead).all fun g => T.eval (enc1 M T s) t bd [] g) &&
        (((b.guards.filter fun g => !isOtherRead g).flatMap Built.Pred.split2).all fun g =>
          T.eval (enc1 M T s) t bd [] g))
      (parentCond M s a) (by
        intro e' he' k hk ps hc1 _ t'
        have : e' = e := Option.some.inj (he'.symm.trans he)
        subst this
        rw [other_guards hc h2 hI ha he hbi hen hpo hco hfo hcp (slots_lt hk) hc1 t',
          quant_guards hc hI hqo t' (k :: ps) rfl _]
        rfl) t
    refine Iff.trans ?_ hq
    have hdp : (dropPR b).params = b.params := rfl
    rw [hdp]
    apply Iff.of_eq
    congr 1
    apply flatMap_congr'
    intro bd _
    rw [effects_dropPR]
    apply List.filter_congr
    intro t' _
    rw [all_partition isOtherRead, all_split _ _ _ _ (b.guards.filter fun g => !isOtherRead g),
      Bool.and_left_comm]
    rfl
  constructor
  · rintro ⟨j, b, hb, rfl, hj⟩
    obtain ⟨b', hb', ht⟩ := (mem_succ_iff _ j t).mp hj
    rw [hb] at hb'; cases hb'
    have hbm := List.mem_of_getElem? hb
    obtain ⟨a, ha, han⟩ := hnamed b hbm
    obtain ⟨b', hf, hab⟩ := hacts a ha
    rw [han, find?_name (name := (·.name)) hanames hbm] at hf
    cases hf
    obtain ⟨e, he, k, hk, hd, os, hos, hpc, r, hr, rfl⟩ := (hact ha hab).mp ht
    obtain ⟨ja, hja⟩ := List.mem_iff_getElem?.mp ha
    obtain ⟨l, hl, hla⟩ := (succ_core2a_label h2 ja).mpr
      ⟨a, hja, e, he, k, hk, hd, os, hos, hpc, r, hr, rfl⟩
    exact ⟨l, _, a, hl, hla ▸ hja, han, rfl⟩
  · rintro ⟨l, t0, a, hl, hla, rfl, rfl⟩
    obtain ⟨a', hja, e, he, k, hk, hd, os, hos, hpc, r, hr, rfl⟩ :=
      (succ_core2a_label h2 l.act).mp ⟨l, hl, rfl⟩
    rw [hla] at hja; cases hja
    have ha := List.mem_of_getElem? hla
    obtain ⟨b, hf, hab⟩ := hacts a ha
    have hbn : b.name = a.name := by simpa using List.find?_some hf
    obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp (List.mem_of_find?_eq_some hf)
    exact ⟨j, b, hj, hbn, (mem_succ_iff _ j _).mpr
      ⟨b, hj, (hact ha hab).mpr ⟨e, he, k, hk, hd, os, hos, hpc, r, hr, rfl⟩⟩⟩

/-- Lemma I1 of `Core₂ₐ`, the step: a step of `M` is one of `M2`, which keeps `Inv1`. -/
theorem inv_succ2 (hc : Base1 (M2 M) T β) (h2 : Core2a M) {s : State}
    (hI : Inv1 M T β.intMax s) {l : Label} {t : State} (hl : (l, t) ∈ M.succ β.intMax s) :
    Inv1 M T β.intMax t := by
  obtain ⟨a, hja, e, he, k, hk, hd, os, hos, -, r, hr, rfl⟩ :=
    (succ_core2a_label h2 l.act).mp ⟨l, hl, rfl⟩
  have hja' : (M2 M).acts[l.act]? = some (paramAct a) := by
    simp [M2, List.getElem?_map, hja]
  obtain ⟨l', hl', -⟩ := (succ_core1_label hc.core l.act).mpr
    ⟨paramAct a, hja', e, he, k, hk, hd, os, hos, r, hr, rfl⟩
  exact inv_succ1 hc hI hl'

theorem starts_M2 : (M2 M).starts = M.starts := by
  funext β e i k
  simp only [Model.starts, created_M2]

theorem inits_M2 : (M2 M).inits β = M.inits β := by
  simp only [Model.inits, Model.startVals, starts_M2, created_M2]
  rfl

theorem inv_reach2 (hc : Base1 (M2 M) T β) (h2 : Core2a M)
    (hinv0 : ∀ s ∈ M.inits β, Inv1 M T β.intMax s) {s : State} (h : (M.lts β).Reach s) :
    Inv1 M T β.intMax s := by
  induction h with
  | init h => exact hinv0 _ h
  | step _ hst ih => exact inv_succ2 hc h2 ih hst

/-- The soundness of the local check of `Core₂ₐ`: if `check2 M T β` holds, the built system's
reachable states are the encodings `enc1` of the model's, and from each, the built steps by the
action of a name are the encodings of the model's steps by the action of that name. -/
theorem check2_sound (h : check2 M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) := by
  have hc := base_of_check2 h
  have h' := h
  simp only [check2, Bool.and_eq_true, Bool.not_eq_true', List.all_eq_true, List.any_eq_true,
    beq_iff_eq] at h'
  obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨⟨h2a, -⟩, hn⟩, -⟩, -⟩, -⟩, -⟩, -⟩, hnamed⟩, -⟩, hactsB⟩ := h'
  have h2 := Core2a.of h2a
  have hacts : ∀ a ∈ M.acts, ∃ b, T.acts.find? (·.name == a.name) = some b ∧
      actOk2 M T β.intMax a b = true := by
    intro a ha
    have := hactsB a ha
    split at this
    · exact ⟨_, by assumption, this⟩
    · cases this
  have hanames : (T.acts.map (·.name)).Nodup' = true := by
    simp only [namesOk1, namesOk, Bool.and_eq_true] at hn
    exact hn.1.2
  have hc1 := core1_M2 h2a
  have hinit : ∀ t, t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = enc1 M T s := by
    intro t
    rw [inits_enc1_of hc hc1 t, inits_M2]
    rfl
  have hinv0 : ∀ s ∈ M.inits β, Inv1 M T β.intMax s := by
    intro s hs
    exact inv_init1 hc hc1 (by rw [inits_M2]; exact hs)
  have hstep : ∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0 := by
    intro s hs n t
    simp only [builtLts, namedLts]
    rw [succ_enc2 hc h2 hacts hnamed hanames (inv_reach2 hc h2 hinv0 hs) t n]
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
      obtain ⟨a, ha, -⟩ := (succ_core2a_label h2 l.act).mp ⟨l, hst, rfl⟩
      exact LTS.Reach.step (ih ⟨s0, hs, rfl⟩) ((hstep s0 hs a.name _).mpr ⟨t0, ⟨l, a, hst, ha, rfl⟩, rfl⟩)

end RdraIsh.Deep
