import RdraIsh.Deep.LocalSSound
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The reachable graphs of split use cases

docs/design/lean-deep-compile.md, "Split use cases". The encoding `encS` of a model state is
`enc1` of the model without the split in the built system without the run var, with the run
column appended: the run marks of the first step's entity. A reachable state's rows carry no
run mark but on the first step's entity, where a row that is not absent may carry mark `1`
(`RunInv`).
-/

namespace RdraIsh.Deep

/-! ## Run marks -/

theorem trimZeros_zero : trimZeros [0] = [] := rfl

theorem trimZeros_one : trimZeros [1] = [1] := rfl

theorem setRun_runs {r : Row} (h : r.runs = [] ∨ r.runs = [1]) (v : Nat) :
    (r.setRun 0 v).runs = trimZeros [v] := by
  rcases h with h | h <;> simp [Row.setRun, h]

theorem eraseRow_setRun (r : Row) (u v : Nat) : eraseRow (r.setRun u v) = eraseRow r := rfl

/-- The run marks of a state: none but on entity `A`, where a row that is not absent may carry
mark `1`. -/
def RunInv (A : Nat) (s : State) : Prop :=
  ∀ e, ∀ r ∈ s.rows e, (r.ex = .absent → r.runs = []) ∧ (r.runs = [] ∨ (e = A ∧ r.runs = [1]))

theorem RunInv.row {A : Nat} {s : State} (h : RunInv A s) (e k : Nat) :
    ((s.row e k).ex = .absent → (s.row e k).runs = []) ∧
      ((s.row e k).runs = [] ∨ (e = A ∧ (s.row e k).runs = [1])) := by
  unfold State.row
  rw [List.getD_eq_getElem?_getD]
  cases hk : (s.rows e)[k]? with
  | none => simp
  | some r => exact h e r (List.mem_of_getElem? hk)

theorem RunInv.runs {A : Nat} {s : State} (h : RunInv A s) (e k : Nat) :
    (s.row e k).runs = [] ∨ (s.row e k).runs = [1] := by
  rcases (h.row e k).2 with h | ⟨-, h⟩
  · exact Or.inl h
  · exact Or.inr h

theorem RunInv.ne {A : Nat} {s : State} (h : RunInv A s) {e : Nat} (he : e ≠ A) (k : Nat) :
    (s.row e k).runs = [] := by
  rcases (h.row e k).2 with h | ⟨h, -⟩
  · exact h
  · exact absurd h he

theorem run_of_runs {r : Row} (h : r.runs = [] ∨ r.runs = [1]) :
    r.runs = (if r.run 0 = 1 then [1] else []) := by
  rcases h with h | h <;> simp [Row.run, h]

theorem rows_put_same (s : State) (e i : Nat) (r : Row) :
    (s.put e i r).rows e = (s.rows e).set i r := by
  unfold State.put State.rows
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set_self']
  cases h : s[e]? with
  | none => simp
  | some rows => simp

theorem mem_rows_put {s : State} {e i e' : Nat} {r x : Row} (h : x ∈ (s.put e i r).rows e') :
    x ∈ s.rows e' ∨ (e' = e ∧ x = r) := by
  by_cases he : e = e'
  · subst he
    rw [rows_put_same] at h
    rcases List.mem_or_eq_of_mem_set h with h | h
    · exact Or.inl h
    · exact Or.inr ⟨rfl, h⟩
  · rw [rows_put_ne he] at h
    exact Or.inl h

theorem RunInv.put {A : Nat} {s : State} (h : RunInv A s) {e i : Nat} {r : Row}
    (h1 : r.ex = .absent → r.runs = []) (h2 : r.runs = [] ∨ (e = A ∧ r.runs = [1])) :
    RunInv A (s.put e i r) := by
  intro e' x hx
  rcases mem_rows_put hx with hx | ⟨rfl, rfl⟩
  · exact h e' x hx
  · exact ⟨h1, h2⟩

/-- The run column of entity `A`: its rows' marks. -/
def runCol (A : Nat) (s : State) : List Nat := (s.rows A).map (·.run 0)

theorem runCol_put_ne {A : Nat} {s : State} {e i : Nat} {r : Row} (h : e ≠ A) :
    runCol A (s.put e i r) = runCol A s := by
  simp only [runCol, rows_put_ne h]

theorem runCol_put (A : Nat) (s : State) (i : Nat) (r : Row) :
    runCol A (s.put A i r) = (runCol A s).set i (r.run 0) := by
  simp only [runCol, rows_put_same, List.map_set]

theorem getD_runCol (A : Nat) (s : State) (k : Nat) : (runCol A s).getD k 0 = (s.row A k).run 0 := by
  simp only [runCol, State.row, List.getD_eq_getElem?_getD, List.getElem?_map]
  cases (s.rows A)[k]? <;> rfl

theorem length_runCol (A : Nat) (s : State) : (runCol A s).length = (s.rows A).length := by
  simp [runCol]

theorem put_row_self {s : State} {e j : Nat} (hj : j < (s.rows e).length) :
    s.put e j (s.row e j) = s := by
  unfold State.put
  have he := State.lt_length_of_rows' hj
  have : (s.rows e).set j (s.row e j) = s.rows e := by
    simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hj]
  rw [this]
  simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem he]

/-! ## A one-row action of `Core₁` from a state with run marks -/

section Core1

variable {M : Model} {T : TS} {β : Bounds}

/-- `act_step1` at the bindings whose row is slot `k`. -/
theorem act_step1_at {M : Model} {T : TS} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} (ha : a ∈ M.acts) {b : Built.Action}
    (hab : actOk1 M T β.intMax a b = true) (k : Nat) (t : Built.State) :
    (∃ bd ∈ T.bindings (enc1 M T s) b.params, bd.getD 0 0 = k ∧
        t ∈ (T.effects b bd (enc1 M T s)).filter fun t =>
          b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ k ∈ a.slots s ∧
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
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
  have hstep := fun k hk ps hps hps' => bind_step1 hc hI ha hab he hbi hen (k := k) hk ps hps hps' t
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
    constructor
    · rintro ⟨_, ⟨k', hk, ps, hps, rfl⟩, hk0, ht⟩
      simp only [List.getD_cons_zero] at hk0
      subst hk0
      obtain ⟨hd, r, hr, rfl⟩ := (hstep k' hk ps (fun _ => (cartesian_length hps).trans (by simp))
        (fun h => absurd hcr h)).mp ht
      simp only [hcr, ↓reduceIte] at hr
      exact ⟨hk, hd, _, ⟨ps, hps, rfl⟩, r, hr, rfl⟩
    · rintro ⟨hk, hd, os, ⟨ps, hps, rfl⟩, r, hr, rfl⟩
      refine ⟨_, ⟨k, hk, ps, hps, rfl⟩, rfl, (hstep k hk ps (fun _ => (cartesian_length hps).trans (by simp))
        (fun h => absurd hcr h)).mpr ⟨hd, r, ?_, rfl⟩⟩
      simpa [hcr] using hr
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
    constructor
    · rintro ⟨_, ⟨k', hk, rfl⟩, hk0, ht⟩
      simp only [List.getD_cons_zero] at hk0
      subst hk0
      obtain ⟨hd, r, hr, rfl⟩ := (hstep k' hk [] (fun h => absurd h hcr) (fun _ => rfl)).mp ht
      simp only [hcr, ↓reduceIte] at hr
      exact ⟨hk, hd, r, hr, rfl⟩
    · rintro ⟨hk, hd, r, hr, rfl⟩
      exact ⟨_, ⟨k, hk, rfl⟩, rfl, (hstep k hk [] (fun h => absurd h hcr) (fun _ => rfl)).mpr
        ⟨hd, r, by simpa [hcr] using hr, rfl⟩⟩


theorem post_put_erase {a : Act} (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {os : List (Option Nat)} {s : State} {k : Nat} {t : Built.State} :
    (∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) os ((eraseS s).row a.ent k),
        t = enc1 M T ((eraseS s).put a.ent k r)) ↔
      ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
        t = enc1 M T (s.put a.ent k r) := by
  rw [row_erase]
  constructor
  · rintro ⟨r', hr', rfl⟩
    obtain ⟨r, hr, rfl⟩ := (post_erase hcp _ r').mp hr'
    exact ⟨r, hr, by rw [← put_erase, enc1_erase]⟩
  · rintro ⟨r, hr, rfl⟩
    exact ⟨eraseRow r, (post_erase hcp _ _).mpr ⟨r, hr, rfl⟩, by rw [← put_erase, enc1_erase]⟩

/-- A `Core₁` action's built steps from the encoding of a state whose rows without their run
marks satisfy `Inv1`. -/
theorem act_erase (hc : Base1 M T β) {s : State} (hI : Inv1 M T β.intMax (eraseS s))
    {a : Act} (ha : a ∈ M.acts) {b : Built.Action} (hab : actOk1 M T β.intMax a b = true)
    (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have h := act_step1 hc hI ha hab t
  rw [enc1_erase] at h
  unfold stepOf
  rw [h]
  simp only [slots_erase, deleteOk_erase, ownerChoices_erase, post_put_erase (hc.core.copies a ha)]

/-- `act_erase` at the bindings whose row is slot `k`. -/
theorem act_at_erase (hc : Base1 M T β) {s : State} (hI : Inv1 M T β.intMax (eraseS s))
    {a : Act} (ha : a ∈ M.acts) {b : Built.Action} (hab : actOk1 M T β.intMax a b = true)
    (k : Nat) (t : Built.State) :
    (∃ bd ∈ T.bindings (enc1 M T s) b.params, bd.getD 0 0 = k ∧
        t ∈ (T.effects b bd (enc1 M T s)).filter fun t =>
          b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ k ∈ a.slots s ∧
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have h := act_step1_at hc hI ha hab k t
  rw [enc1_erase] at h
  rw [h]
  simp only [slots_erase, deleteOk_erase, ownerChoices_erase, post_put_erase (hc.core.copies a ha)]

end Core1

/-! ## The model's steps by name -/

/-- The name of a step's action: a use case's, or, on the label of a split use case's step
(`slot2` of `1000 + n`), its step `n`'s. -/
def Model.stepName (M : Model) (l : Label) : Option String :=
  match l.slot2 with
  | some k => if k < 1000 then (M.acts[l.act]?).map (·.name)
      else ((M.splits[l.act]?).bind (·.steps[k - 1000]?)).map (·.name)
  | none => (M.acts[l.act]?).map (·.name)

/-- The model's transition system with each step labelled by the name of its action, a split
use case's steps by theirs. -/
def namedLtsS (M : Model) (β : Bounds) : LTS State String where
  init s := s ∈ M.inits β
  step s n t := ∃ l, (l, t) ∈ M.succ β.intMax s ∧ M.stepName l = some n

theorem splitSucc_label {M : Model} {m : Nat} {s t : State} {u n : Nat} {sp : Split} {a : Act}
    {l : Label} (h : (l, t) ∈ M.splitSucc m s u n sp a) :
    l.act = u ∧ l.slot2 = some (1000 + n) := by
  unfold Model.splitSucc at h
  cases he : M.ents[a.ent]? with
  | none => simp [he] at h
  | some e =>
    simp only [he, List.mem_flatMap, List.mem_filter, List.mem_ite_nil_left, List.mem_map,
      Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true'] at h
    obtain ⟨i, -, -, os, -, r, -, bound, -, heq⟩ := h
    cases heq
    exact ⟨rfl, rfl⟩

theorem succActs_label {M : Model} (hc : ∀ a ∈ M.acts, a.other = none) {m : Nat} {s t : State}
    {l : Label} (h : (l, t) ∈ M.succActs m s) : l.slot2 = none := by
  rw [succActs_branch] at h
  simp only [List.mem_flatMap, Prod.exists, List.mem_zipIdx_iff_getElem?] at h
  obtain ⟨a, k, hk, hl⟩ := h
  have hao := hc a (List.mem_of_getElem? hk)
  simp only [Model.branch, hao] at hl
  split at hl
  · simp at hl
  · simp only [List.mem_flatMap, List.mem_ite_nil_left, List.mem_map] at hl
    obtain ⟨_, -, -, _, -, _, -, heq⟩ := hl
    cases heq
    rfl

/-! ## The context of a split use case -/

section Ctx

variable {M : Model} {T : TS} {β : Bounds}

/-- The encoding of a model state: `enc1` of the model without the split in the built system
without the run var, and the run column. -/
def SCtx.enc (c : SCtx M T β) (s : State) : Built.State :=
  enc1 (MS M) (TS0 T c.rv) s ++ [runCol c.a1.ent s]

theorem SCtx.checked (c : SCtx M T β) : Checked1 (MS M) (TS0 T c.rv) β := Checked1.of c.hc1

theorem SCtx.core (c : SCtx M T β) : Core1 (MS M) := c.checked.core

theorem SCtx.idx1 (c : SCtx M T β) : (MS M).acts[M.acts.length]? = some c.a1 := by
  simp [MS, c.hspl, c.hsteps]

theorem SCtx.idx2 (c : SCtx M T β) : (MS M).acts[M.acts.length + 1]? = some c.a2 := by
  simp [MS, c.hspl, c.hsteps]

theorem SCtx.mem1 (c : SCtx M T β) : c.a1 ∈ (MS M).acts := List.mem_of_getElem? c.idx1

theorem SCtx.mem2 (c : SCtx M T β) : c.a2 ∈ (MS M).acts := List.mem_of_getElem? c.idx2

theorem SCtx.acts_mem (_c : SCtx M T β) {a : Act} (ha : a ∈ M.acts) : a ∈ (MS M).acts := by
  simp [MS, ha]

theorem SCtx.length_enc1 (c : SCtx M T β) (s : State) :
    (enc1 (MS M) (TS0 T c.rv) s).length = c.rv := by
  simp only [enc1, zmap_length, enc_length, TS0, List.length_take]
  have := c.hrun.last
  omega

theorem find?_TS0 (rv : Nat) (T : TS) (n : String) :
    (TS0 T rv).acts.find? (·.name == n) = (T.acts.find? (·.name == n)).map (stripRun rv) := by
  simp only [TS0, List.find?_map]
  rfl

/-- The built action of a model action without the split, without the run var. -/
theorem SCtx.ok (c : SCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∃ b, T.acts.find? (·.name == a.name) = some b ∧
      actOk1 (MS M) (TS0 T c.rv) β.intMax a (stripRun c.rv b) = true := by
  obtain ⟨b0, hf, hab⟩ := c.checked.acts a ha
  rw [find?_TS0] at hf
  cases hf' : T.acts.find? (·.name == a.name) with
  | none => rw [hf'] at hf; cases hf
  | some b =>
    rw [hf'] at hf
    cases hf
    exact ⟨b, rfl, hab⟩

theorem SCtx.ok1 (c : SCtx M T β) :
    actOk1 (MS M) (TS0 T c.rv) β.intMax c.a1 (stripRun c.rv c.b1) = true := by
  obtain ⟨b, hf, hab⟩ := c.ok c.mem1
  rw [c.hb1] at hf; cases hf; exact hab

theorem SCtx.ok2 (c : SCtx M T β) :
    actOk1 (MS M) (TS0 T c.rv) β.intMax c.a2 (stripRun c.rv c.b2) = true := by
  obtain ⟨b, hf, hab⟩ := c.ok c.mem2
  rw [c.hb2] at hf; cases hf; exact hab

theorem ent_of_actOk1 {M : Model} {T : TS} {m : Nat} {a : Act} {b : Built.Action}
    (h : actOk1 M T m a b = true) : ∃ e, M.ents[a.ent]? = some e := by
  unfold actOk1 at h
  cases he : M.ents[a.ent]? with
  | none => simp [he] at h
  | some e => exact ⟨e, rfl⟩

/-- A successor of the model is a use case's or one of the split's two steps'. -/
theorem SCtx.mem_succ (c : SCtx M T β) {m : Nat} {s t : State} {l : Label} :
    (l, t) ∈ M.succ m s ↔ (l, t) ∈ M.succActs m s ∨ (l, t) ∈ M.splitSucc m s 0 0 c.sp c.a1 ∨
      (l, t) ∈ M.splitSucc m s 0 1 c.sp c.a2 := by
  unfold Model.succ
  rw [c.hspl]
  simp [List.zipIdx, c.hsteps]

theorem SCtx.stepName_acts (c : SCtx M T β) {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succActs m s) : M.stepName l = (M.acts[l.act]?).map (·.name) := by
  have := succActs_label (fun a ha => c.core.other a (c.acts_mem ha)) h
  simp [Model.stepName, this]

theorem SCtx.stepName_split (c : SCtx M T β) {m : Nat} {s t : State} {l : Label} {n : Nat}
    {a : Act} (h : (l, t) ∈ M.splitSucc m s 0 n c.sp a) :
    M.stepName l = (c.sp.steps[n]?).map (·.name) := by
  obtain ⟨h1, h2⟩ := splitSucc_label h
  simp only [Model.stepName, h2, h1, c.hspl]
  simp [show ¬ (1000 + n < 1000) by omega]

/-- The steps of the use cases labelled with action `j`. -/
theorem SCtx.succActs_iff (c : SCtx M T β) {m : Nat} {s t : State} (j : Nat) :
    (∃ l, (l, t) ∈ M.succActs m s ∧ l.act = j) ↔
      ∃ a, M.acts[j]? = some a ∧ ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k), t = s.put a.ent k r := by
  by_cases hj : j < M.acts.length
  · rw [succActs_MS hj, succ_core1_label c.core j, MS_acts_lt hj]
    exact Iff.rfl
  · have hn : M.acts[j]? = none := List.getElem?_eq_none (by omega)
    rw [mem_succActs_at, hn]
    simp

end Ctx

/-! ## A step's row and the run marks -/

theorem setRun_run {r : Row} (h : r.runs = [] ∨ r.runs = [1]) (v : Nat) : (r.setRun 0 v).run 0 = v := by
  simp only [Row.run, setRun_runs h]
  cases v <;> simp [trimZeros]

theorem post_ne_absent {a : Act} {s : State} {k : Nat} (hk : k ∈ a.slots s) {m : Nat} {e : Ent}
    {hl : Row → Guard → Bool} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e hl pv os (s.row a.ent k)) : r.ex ≠ .absent := by
  obtain ⟨hc, hu, hd⟩ := Act.post_shape hr
  have hex := (Act.ex_of_mem_slots hk).2
  cases hkind : a.kind with
  | create => simp [(hc hkind).1]
  | update => simp [(hu hkind).1, hex, hkind]
  | delete => simp [hd hkind]

/-- A step's row keeps its run marks, but a created one, which had none. -/
theorem post_runs_eq {A : Nat} {s : State} (hR : RunInv A s) {a : Act} {k : Nat}
    (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) : r.runs = (s.row a.ent k).runs := by
  rw [post_runs hcp hr]
  split
  · rename_i hc
    have hex := (Act.ex_of_mem_slots hk).2
    simp only [hc, ↓reduceIte] at hex
    exact ((hR.row a.ent k).1 hex).symm
  · rfl

theorem RunInv.post {A : Nat} {s : State} (hR : RunInv A s) {a : Act} {k : Nat}
    (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) : RunInv A (s.put a.ent k r) := by
  have hrun := post_runs_eq hR hk hcp hr
  apply hR.put
  · intro h; exact absurd h (post_ne_absent hk hr)
  · rw [hrun]; exact (hR.row a.ent k).2

theorem runCol_post {A : Nat} {s : State} (hR : RunInv A s) {a : Act} {k : Nat}
    (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) :
    runCol A (s.put a.ent k r) = runCol A s := by
  by_cases hA : a.ent = A
  · rw [← hA, runCol_put]
    have hrun : r.run 0 = (s.row a.ent k).run 0 := by
      simp only [Row.run, post_runs_eq hR hk hcp hr]
    rw [hrun, ← getD_runCol]
    have hkl : k < (runCol a.ent s).length := by
      rw [length_runCol]; exact (Act.ex_of_mem_slots hk).1
    rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hkl, Option.getD_some,
      List.set_getElem_self]
  · exact runCol_put_ne hA

theorem eraseRow_of_runs {r : Row} (h : r.runs = []) : eraseRow r = r := by
  cases r; simp_all [eraseRow]

theorem eraseS_of_runs {s : State} (h : ∀ e, ∀ r ∈ s.rows e, r.runs = []) : eraseS s = s := by
  unfold eraseS
  have hrows : ∀ rows ∈ s, rows.map eraseRow = rows := by
    intro rows hrows
    obtain ⟨e, he⟩ := List.mem_iff_getElem?.mp hrows
    have : ∀ r ∈ rows, eraseRow r = r := fun r hr => eraseRow_of_runs (h e r
      (by simp [State.rows, List.getD_eq_getElem?_getD, he, hr]))
    rw [List.map_congr_left this, List.map_id']
  rw [List.map_congr_left hrows, List.map_id']

/-- The initial states carry no run marks. -/
theorem init_runs {M : Model} {β : Bounds} {s : State} (hs : s ∈ M.inits β) :
    ∀ e, ∀ r ∈ s.rows e, r.runs = [] := by
  intro e r hr
  unfold Model.inits at hs
  cases hse : s[e]? with
  | none => simp [State.rows, List.getD_eq_getElem?_getD, hse] at hr
  | some rows =>
    have hr' : r ∈ rows := by simpa [State.rows, List.getD_eq_getElem?_getD, hse] using hr
    obtain ⟨xs, hxs, hrowsmem⟩ := mem_cartesian hs hse
    simp only [List.getElem?_map, List.getElem?_zipIdx, Option.map_eq_some_iff] at hxs
    obtain ⟨⟨ent, ei⟩, hent, rfl⟩ := hxs
    obtain ⟨i, hi⟩ := List.mem_iff_getElem?.mp hr'
    obtain ⟨ys, hys, hrow⟩ := mem_cartesian hrowsmem hi
    simp only [List.getElem?_map, Option.map_eq_some_iff] at hys
    obtain ⟨_, _, rfl⟩ := hys
    simp only [List.mem_flatMap, List.mem_map] at hrow
    obtain ⟨_, _, _, _, rfl⟩ := hrow
    rfl

/-! ## The invariant -/

section Inv

variable {M : Model} {T : TS} {β : Bounds}

/-- The invariant of a split use case: `Inv1` of the model without the split, of the rows
without their run marks; and `RunInv`. -/
def SCtx.Inv (c : SCtx M T β) (s : State) : Prop :=
  Inv1 (MS M) (TS0 T c.rv) β.intMax (eraseS s) ∧ RunInv c.a1.ent s

theorem SCtx.guards (c : SCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [] := c.core.guards a ha

theorem SCtx.copies (c : SCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none := c.core.copies a ha

/-- `Inv1` of the rows without their run marks holds after a step of the model without the
split. -/
theorem SCtx.inv_erase (c : SCtx M T β) {s : State}
    (hI : Inv1 (MS M) (TS0 T c.rv) β.intMax (eraseS s)) {j : Nat} {a : Act}
    (hj : (MS M).acts[j]? = some a) {e : Ent} (he : M.ents[a.ent]? = some e) {k : Nat}
    (hk : k ∈ a.slots s) (hd : a.kind = .delete → M.deleteOk s a.ent k = true)
    {os : List (Option Nat)} (hos : os ∈ a.ownerChoices e s) {r : Row}
    (hr : r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k)) :
    Inv1 (MS M) (TS0 T c.rv) β.intMax (eraseS (s.put a.ent k r)) := by
  have hcp := c.copies (List.mem_of_getElem? hj)
  obtain ⟨l, hl, -⟩ := (succ_core1_label c.core (m := β.intMax) (s := eraseS s)
    (t := eraseS (s.put a.ent k r)) j).mpr
    ⟨a, hj, e, he, k, by rw [slots_erase]; exact hk, by rw [deleteOk_erase]; exact hd, os,
      by rw [ownerChoices_erase]; exact hos, eraseRow r,
      by rw [row_erase]; exact (post_erase hcp _ _).mpr ⟨r, hr, rfl⟩, put_erase _ _ _ _⟩
  exact inv_succ1 c.checked.base hI hl

end Inv

/-! ## The built steps -/

section Steps

variable {M : Model} {T : TS} {β : Bounds}

theorem name_inj {l : List Act} (hn : (l.map (·.name)).Nodup' = true) {a a' : Act} (ha : a ∈ l)
    (ha' : a' ∈ l) (h : a.name = a'.name) : a = a' := by
  have h1 := find?_name (name := (·.name)) hn ha
  have h2 := find?_name (name := (·.name)) hn ha'
  rw [← h] at h2
  rw [h1] at h2
  exact Option.some.inj h2

theorem SCtx.tnames (c : SCtx M T β) : (T.acts.map (·.name)).Nodup' = true := by
  have := c.checked.anames
  simpa [TS0, List.map_map, Function.comp_def, stripRun] using this

theorem SCtx.strip_other (c : SCtx M T β) {b : Action} (hb : b ∈ T.acts) (h1 : b.name ≠ c.a1.name)
    (h2 : b.name ≠ c.a2.name) : stripRun c.rv b = b := by
  have ho := (List.all_eq_true.mp c.hother) b hb
  simp only [Bool.or_eq_true, beq_iff_eq, h1, h2, false_or, Bool.and_eq_true,
    List.all_eq_true, Bool.not_eq_true'] at ho
  obtain ⟨⟨hg, he⟩, hp⟩ := ho
  cases b with
  | mk name params guards effects =>
  simp only [stripRun] at *
  congr 1
  · apply List.filter_eq_self.mpr
    intro p hp'
    have := hp p hp'
    cases hr : p.role <;> simp_all [notEarlier]
  · exact List.filter_eq_self.mpr (fun g hg' => by simp [hg g hg'])
  · exact List.filter_eq_self.mpr (fun x hx => he x hx)

/-- An ordinary built action steps as the use case of its name. -/
theorem SCtx.step_ord (c : SCtx M T β) {s : State} (hI : c.Inv s) {b : Action} (hb : b ∈ T.acts)
    (h1 : b.name ≠ c.a1.name) (h2 : b.name ≠ c.a2.name) (t : Built.State) :
    t ∈ stepOf T b (c.enc s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succActs β.intMax s ∧ (M.acts[l.act]?).map (·.name) = some b.name) ∧
        t = c.enc t0 := by
  have hsb := c.strip_other hb h1 h2
  have hb0 : b ∈ (TS0 T c.rv).acts := List.mem_map.mpr ⟨b, hb, hsb⟩
  obtain ⟨a, ha, han⟩ := c.checked.named b hb0
  have haM : a ∈ M.acts := by
    simp only [MS, c.hspl, c.hsteps, List.flatMap_cons, List.flatMap_nil, List.append_nil,
      List.mem_append, List.mem_cons, List.not_mem_nil, or_false] at ha
    rcases ha with ha | rfl | rfl
    · exact ha
    · exact absurd han.symm h1
    · exact absurd han.symm h2
  obtain ⟨b', hf, hab⟩ := c.ok ha
  have hfb : T.acts.find? (·.name == a.name) = some b := by
    rw [han]; exact find?_name (name := (·.name)) c.tnames hb
  rw [hfb] at hf; cases hf
  rw [hsb] at hab
  obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp haM
  have hcp := c.copies ha
  unfold SCtx.enc
  rw [step_other c hb h1 h2 (c.length_enc1 s) _ t]
  simp only [act_erase c.checked.base hI.1 ha hab]
  constructor
  · rintro ⟨_, ⟨e, he, k, hk, hd, os, hos, r, hr, rfl⟩, rfl⟩
    refine ⟨s.put a.ent k r, ?_, by rw [runCol_post hI.2 hk hcp hr]⟩
    obtain ⟨l, hl, hla⟩ := (c.succActs_iff j).mpr ⟨a, hj, e, he, k, hk, hd, os, hos, r, hr, rfl⟩
    exact ⟨l, hl, by rw [hla, hj]; simp [han]⟩
  · rintro ⟨t0, ⟨l, hl, hn⟩, rfl⟩
    obtain ⟨a', hj', e, he, k, hk, hd, os, hos, r, hr, rfl⟩ :=
      (c.succActs_iff l.act).mp ⟨l, hl, rfl⟩
    have : a' = a := by
      rw [hj'] at hn
      simp only [Option.map_some, Option.some.injEq] at hn
      exact name_inj c.hnames (c.acts_mem (List.mem_of_getElem? hj')) ha (hn.trans han.symm)
    subst this
    exact ⟨_, ⟨e, he, k, hk, hd, os, hos, r, hr, rfl⟩, by rw [runCol_post hI.2 hk hcp hr]⟩

theorem post_runs01 {A : Nat} {s : State} (hR : RunInv A s) {a : Act} {k : Nat}
    (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) : r.runs = [] ∨ r.runs = [1] := by
  rw [post_runs_eq hR hk hcp hr]; exact hR.runs a.ent k

theorem enc1_put_setRun {M : Model} {T : TS} (s : State) (e k : Nat) (r : Row) (u v : Nat) :
    enc1 M T (s.put e k (r.setRun u v)) = enc1 M T (s.put e k r) := by
  rw [← enc1_erase, put_erase, eraseRow_setRun, ← put_erase, enc1_erase]

theorem bindings_append_one (T : TS) (S : Built.State) (P : List Param) (p : Param) :
    T.bindings S (P ++ [p]) = (T.bindings S P).flatMap fun bd => (T.candidates S p).map (bd ++ [·]) := by
  induction P with
  | nil =>
    simp only [List.nil_append, TS.bindings, List.foldr_cons, List.foldr_nil, List.map_cons,
      List.map_nil, List.flatMap_cons, List.flatMap_nil, List.append_nil, List.nil_append]
    induction T.candidates S p with
    | nil => rfl
    | cons x xs ih => simp [ih]
  | cons q P ih =>
    simp only [List.cons_append, TS.bindings, List.foldr_cons] at ih ⊢
    rw [ih]
    simp only [List.flatMap_assoc, List.map_flatMap, List.flatMap_map, List.map_map]
    rfl

theorem length_mem_bindings {T : TS} {S : Built.State} :
    ∀ {P : List Param} {bd : List Nat}, bd ∈ T.bindings S P → bd.length = P.length
  | [], bd, h => by simp [TS.bindings] at h; simp [h]
  | q :: P, bd, h => by
    simp only [TS.bindings, List.foldr_cons, List.mem_flatMap, List.mem_map] at h
    obtain ⟨k, -, bd', hbd', rfl⟩ := h
    simp [length_mem_bindings (P := P) hbd']

/-- The first step's built action steps as the first step. -/
theorem SCtx.step_b1 (c : SCtx M T β) {s : State} (hI : c.Inv s) (t : Built.State) :
    t ∈ stepOf T c.b1 (c.enc s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.splitSucc β.intMax s 0 0 c.sp c.a1) ∧ t = c.enc t0 := by
  have hab := c.ok1
  have hcp := c.copies c.mem1
  have hg := c.guards c.mem1
  have hsplit := fun t0 => mem_split0 (M := M) (m := β.intMax) (s := s) (t := t0) c.hsteps hg hcp
  -- The encoding of the first step's successor.
  have henc : ∀ {e k os r}, k ∈ c.a1.slots s →
      r ∈ c.a1.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row c.a1.ent k) →
      c.enc (s.put c.a1.ent k (r.setRun 0 1)) =
        enc1 (MS M) (TS0 T c.rv) (s.put c.a1.ent k r) ++ [(runCol c.a1.ent s).set k 1] := by
    intro e k os r hk hr
    simp only [SCtx.enc, runCol_put, setRun_run (post_runs01 hI.2 hk hcp hr), enc1_put_setRun]
  have hat := act_at_erase c.checked.base hI.1 c.mem1 hab
  unfold SCtx.enc stepOf
  rw [bindings_app c.hrun (c.length_enc1 s), ← stripRun_params1 c]
  simp only [List.mem_flatMap]
  constructor
  · rintro ⟨bd, hbd, ht⟩
    obtain ⟨hr0, t0, ht0, rfl⟩ := (step1_bind c (c.length_enc1 s) _ bd t).mp ht
    obtain ⟨e, he, hk, hd, os, hos, r, hr, rfl⟩ := (hat (bd.getD 0 0) t0).mp ⟨bd, hbd, rfl, ht0⟩
    refine ⟨_, (hsplit _).mpr ⟨e, he, _, hk, ?_, hd, os, hos, r, hr, rfl⟩, (henc hk hr).symm⟩
    rwa [getD_runCol] at hr0
  · rintro ⟨t0, hl, rfl⟩
    obtain ⟨e, he, k, hk, hr0, hd, os, hos, r, hr, rfl⟩ := (hsplit t0).mp hl
    obtain ⟨bd, hbd, hk0, ht0⟩ := (hat k _).mpr ⟨e, he, hk, hd, os, hos, r, hr, rfl⟩
    subst hk0
    exact ⟨bd, hbd, (step1_bind c (c.length_enc1 s) _ bd _).mpr
      ⟨by rwa [getD_runCol], _, ht0, henc hk hr⟩⟩

/-- The successor of the second step: its own row moved and cleared, and the first step's row
cleared. -/
theorem SCtx.enc_split2 (c : SCtx M T β) {s : State} (hR : RunInv c.a1.ent s) {y j : Nat}
    (hj : j < (s.rows c.a1.ent).length) (r : Row) :
    c.enc ((s.put c.a2.ent y (r.setRun 0 0)).put c.a1.ent j
        (((s.put c.a2.ent y (r.setRun 0 0)).row c.a1.ent j).setRun 0 0)) =
      enc1 (MS M) (TS0 T c.rv) (s.put c.a2.ent y r) ++ [(runCol c.a1.ent s).set j 0] := by
  have hrow : (s.put c.a2.ent y (r.setRun 0 0)).row c.a1.ent j = s.row c.a1.ent j :=
    State.row_put_other _ _ _ _ _ _ (Or.inl c.hAB)
  have hj' : j < ((s.put c.a2.ent y (r.setRun 0 0)).rows c.a1.ent).length := by
    rw [State.length_rows_put]; exact hj
  unfold SCtx.enc
  rw [enc1_put_setRun, put_row_self hj', enc1_put_setRun, runCol_put, runCol_put_ne c.hAB.symm,
    hrow, setRun_run (hR.runs _ _)]

/-- The second step's built action steps as the second step. -/
theorem SCtx.step_b2 (c : SCtx M T β) {s : State} (hI : c.Inv s) (t : Built.State) :
    t ∈ stepOf T c.b2 (c.enc s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.splitSucc β.intMax s 0 1 c.sp c.a2) ∧ t = c.enc t0 := by
  have hab := c.ok2
  -- The rows of the first step's entity.
  obtain ⟨eA, heA⟩ := ent_of_actOk1 c.ok1
  obtain ⟨enA, henA⟩ := ent_of_bent c.hbA
  have hmA := ment_of_bent c.checked.mnames c.hbA
  have hlenA : (s.rows c.a1.ent).length = enA.slots := by
    rw [← length_rows_erase]; exact (hI.1 c.bA enA c.a1.ent eA henA hmA heA).2.1
  have hcandA : (TS0 T c.rv).candidates (enc1 (MS M) (TS0 T c.rv) s) ⟨c.bA, .earlier 1⟩ =
      List.range (s.rows c.a1.ent).length := by
    simp [TS.candidates, ent?_TS0, henA, hlenA]
  have hcp := c.copies c.mem2
  have hg := c.guards c.mem2
  have hsplit := fun t0 => mem_split1 (M := M) (m := β.intMax) (s := s) (t := t0) c.hsteps hg hcp
  have hact := act_erase c.checked.base hI.1 c.mem2 hab
  have hstep : ∀ t0, t0 ∈ stepOf (TS0 T c.rv) (stripRun c.rv c.b2) (enc1 (MS M) (TS0 T c.rv) s) ↔
      ∃ bd ∈ (TS0 T c.rv).bindings (enc1 (MS M) (TS0 T c.rv) s) c.P2,
        t0 ∈ ((TS0 T c.rv).effects (stripRun c.rv c.b2) bd (enc1 (MS M) (TS0 T c.rv) s)).filter
          (fun t0 => (stripRun c.rv c.b2).guards.all fun g =>
            (TS0 T c.rv).eval (enc1 (MS M) (TS0 T c.rv) s) t0 bd [] g) := by
    intro t0
    unfold stepOf
    rw [stripRun_params2 c, List.mem_flatMap]
  unfold stepOf
  conv => lhs; rw [SCtx.enc]
  rw [bindings_app c.hrun (c.length_enc1 s), c.hp2, bindings_append_one, hcandA]
  simp only [List.mem_flatMap, List.mem_map, List.mem_range]
  constructor
  · rintro ⟨_, ⟨bd, hbd, j, hj, rfl⟩, ht⟩
    obtain ⟨hj1, t0, ht0, rfl⟩ :=
      (step2_bind c (c.length_enc1 s) _ (length_mem_bindings hbd) j t).mp ht
    obtain ⟨e, he, y, hy, hd, os, hos, r, hr, rfl⟩ := (hact t0).mp ((hstep t0).mpr ⟨bd, hbd, ht0⟩)
    refine ⟨_, (hsplit _).mpr ⟨e, he, y, hy, Or.inr ?_, hd, os, hos, r, hr, j, hj, ?_, rfl⟩,
      (c.enc_split2 hI.2 hj r).symm⟩
    · simp [Row.run, hI.2.ne c.hAB.symm]
    · rwa [getD_runCol] at hj1
  · rintro ⟨t0, hl, rfl⟩
    obtain ⟨e, he, y, hy, -, hd, os, hos, r, hr, j, hj, hj1, rfl⟩ := (hsplit t0).mp hl
    obtain ⟨bd, hbd, ht0⟩ := (hstep _).mp ((hact _).mpr ⟨e, he, y, hy, hd, os, hos, r, hr, rfl⟩)
    exact ⟨_, ⟨bd, hbd, j, hj, rfl⟩,
      (step2_bind c (c.length_enc1 s) _ (length_mem_bindings hbd) j _).mpr
      ⟨by rwa [getD_runCol], _, ht0, c.enc_split2 hI.2 hj r⟩⟩

/-! ## The invariant, step and start -/

theorem RunInv.cleared {A : Nat} {s : State} (hR : RunInv A s) (e i : Nat) {r : Row}
    (hr : r.runs = [] ∨ r.runs = [1]) : RunInv A (s.put e i (r.setRun 0 0)) := by
  have h0 : (r.setRun 0 0).runs = [] := by rw [setRun_runs hr]; rfl
  exact hR.put (fun _ => h0) (Or.inl h0)

/-- Lemma I1 of a split use case, the step: `SCtx.Inv` holds of every successor of a state
satisfying it. -/
theorem SCtx.inv_succ (c : SCtx M T β) {s : State} (hI : c.Inv s) {l : Label} {t : State}
    (hl : (l, t) ∈ M.succ β.intMax s) : c.Inv t := by
  rcases c.mem_succ.mp hl with h | h | h
  · obtain ⟨a, hj, e, he, k, hk, hd, os, hos, r, hr, rfl⟩ :=
      (c.succActs_iff l.act).mp ⟨l, h, rfl⟩
    have hjl : l.act < M.acts.length := (List.getElem?_eq_some_iff.mp hj).1
    have ha := c.acts_mem (List.mem_of_getElem? hj)
    exact ⟨c.inv_erase hI.1 (by rw [MS_acts_lt hjl]; exact hj) he hk hd hos hr,
      hI.2.post hk (c.copies ha) hr⟩
  · obtain ⟨e, he, i, hi, -, hd, os, hos, r, hr, rfl⟩ :=
      (mem_split0 c.hsteps (c.guards c.mem1) (c.copies c.mem1)).mp ⟨l, h⟩
    have h01 := post_runs01 hI.2 hi (c.copies c.mem1) hr
    refine ⟨?_, hI.2.put (fun h => absurd (show r.ex = .absent from h) (post_ne_absent hi hr))
      (Or.inr ⟨rfl, by rw [setRun_runs h01]; rfl⟩)⟩
    rw [put_erase, eraseRow_setRun, ← put_erase]
    exact c.inv_erase hI.1 c.idx1 he hi hd hos hr
  · obtain ⟨e, he, i, hi, -, hd, os, hos, r, hr, j, hj, -, rfl⟩ :=
      (mem_split1 c.hsteps (c.guards c.mem2) (c.copies c.mem2)).mp ⟨l, h⟩
    have hR1 := hI.2.cleared c.a2.ent i (post_runs01 hI.2 hi (c.copies c.mem2) hr)
    refine ⟨?_, hR1.cleared c.a1.ent j (hR1.runs _ _)⟩
    have hj' : j < ((s.put c.a2.ent i (r.setRun 0 0)).rows c.a1.ent).length := by
      rw [State.length_rows_put]; exact hj
    rw [put_erase, eraseRow_setRun, ← put_erase, put_row_self hj', put_erase, eraseRow_setRun,
      ← put_erase]
    exact c.inv_erase hI.1 c.idx2 he hi hd hos hr

theorem inits_MS (M : Model) (β : Bounds) : (MS M).inits β = M.inits β := by
  have hc : (MS M).created = M.created := by
    funext i
    simp [Model.created, Model.allActs, MS]
  have hst : (MS M).starts = M.starts := by
    funext β e i k
    simp only [Model.starts, hc]
  simp only [Model.inits, Model.startVals, hst, hc]
  rfl

/-- Lemma I1 of a split use case, the start. -/
theorem SCtx.inv_init (c : SCtx M T β) {s : State} (hs : s ∈ M.inits β) : c.Inv s := by
  have hr := init_runs hs
  refine ⟨?_, fun e r hr' => ⟨fun _ => hr e r hr', Or.inl (hr e r hr')⟩⟩
  rw [eraseS_of_runs hr]
  exact inits_inv1 c.hc1 s (by rw [inits_MS]; exact hs)

theorem SCtx.inv_reach (c : SCtx M T β) {s : State} (h : (M.lts β).Reach s) : c.Inv s := by
  induction h with
  | init h => exact c.inv_init h
  | step _ hst ih => exact c.inv_succ ih hst

/-! ## The built initial states -/

theorem cartesian_append_single {α : Type} (c : α) :
    ∀ (L : List (List α)), cartesian (L ++ [[c]]) = (cartesian L).map (· ++ [c])
  | [] => by simp [cartesian]
  | xs :: L => by
    simp only [List.cons_append, cartesian, cartesian_append_single c L, List.map_flatMap,
      List.map_map]
    rfl

theorem SCtx.perVar_TS0 (c : SCtx M T β) {v : Nat} (hv : v ≠ c.rv) (y : Var) :
    perVar1 (TS0 T c.rv) v y = perVar1 T v y := by
  have hsv : (TS0 T c.rv).startVals v = T.startVals v := by
    funext k
    simp only [TS.startVals, c.hrun.var? hv]
    rfl
  simp only [perVar1, ent?_TS0, hsv]

theorem SCtx.perVar_run (c : SCtx M T β) {enA : Built.Ent} (henA : T.ent? c.bA = some enA) :
    perVar1 T c.rv c.x = [List.replicate enA.slots 0] := by
  have hsv : (fun k => T.startVals c.rv k) = fun _ => [0] := by
    funext k; simp [TS.startVals, c.hx, c.hxs, c.hxb]
  have hne : (c.rv == enA.exists) = false := by
    simp only [beq_eq_false_iff_ne]
    exact fun h => (c.hrun.ents _ _ henA).1 h.symm
  simp only [perVar1, c.hxk, Option.bind_some, henA, hne, Bool.false_eq_true, ↓reduceIte]
  split
  · rw [show (List.range enA.slots).map (T.startVals c.rv) =
        (List.range enA.slots).map fun _ => [0] from by rw [← hsv],
      cartesian_single (fun _ => [0]) (fun _ => 0) _ (fun _ _ => rfl)]
    simp [List.map_const']
  · rw [c.hxb]

/-- The built initial states: those without the run var, with the run column at none. -/
theorem SCtx.inits (c : SCtx M T β) {enA : Built.Ent} (henA : T.ent? c.bA = some enA) :
    T.inits = (TS0 T c.rv).inits.map (· ++ [List.replicate enA.slots 0]) := by
  have hl := c.hrun.last
  have hvars : T.vars = (TS0 T c.rv).vars ++ [c.x] := by
    have hd : T.vars.drop c.rv = [c.x] := by
      have := c.hx
      simp only [TS.var?] at this
      rw [List.drop_eq_getElem_cons (by omega), List.drop_eq_nil_of_le (by omega)]
      simp [List.getElem?_eq_some_iff.mp this |>.2]
    simp only [TS0]
    rw [← hd, List.take_append_drop]
  rw [inits_cart, inits_cart, ← cartesian_append_single]
  congr 1
  conv => lhs; rw [hvars]
  have hlen : (TS0 T c.rv).vars.length = c.rv := by simp [TS0]; omega
  rw [List.zipIdx_append, List.map_append, hlen]
  simp only [List.zipIdx_cons, List.zipIdx_nil, Nat.zero_add, List.map_cons, List.map_nil,
    c.perVar_run henA]
  congr 1
  apply List.map_congr_left
  rintro ⟨y, v⟩ hyv
  have hv : v < c.rv := by
    have := (List.mem_zipIdx hyv).2.1
    rw [hlen] at this
    omega
  exact (c.perVar_TS0 (Nat.ne_of_lt hv) y).symm

/-! ## The theorem for split use cases -/

theorem SCtx.idx_inj (c : SCtx M T β) {i j : Nat} {x y : Act} (hi : (MS M).acts[i]? = some x)
    (hj : (MS M).acts[j]? = some y) (h : x.name = y.name) : i = j := by
  obtain ⟨hil, rfl⟩ := List.getElem?_eq_some_iff.mp hi
  obtain ⟨hjl, rfl⟩ := List.getElem?_eq_some_iff.mp hj
  exact nodup'_inj c.hnames (by simpa using hil) (by simpa using hjl) (by simpa using h)

theorem SCtx.name_acts_ne (c : SCtx M T β) {j : Nat} {a : Act} (hj : M.acts[j]? = some a) :
    a.name ≠ c.a1.name ∧ a.name ≠ c.a2.name := by
  have hjl : j < M.acts.length := (List.getElem?_eq_some_iff.mp hj).1
  have hj' : (MS M).acts[j]? = some a := by rw [MS_acts_lt hjl]; exact hj
  exact ⟨fun h => by have := c.idx_inj hj' c.idx1 h; omega,
    fun h => by have := c.idx_inj hj' c.idx2 h; omega⟩

theorem SCtx.name12 (c : SCtx M T β) : c.a1.name ≠ c.a2.name := fun h => by
  have := c.idx_inj c.idx1 c.idx2 h; omega

/-- The model's steps by the name of their action. -/
theorem SCtx.named_iff (c : SCtx M T β) {m : Nat} {s t0 : State} {n : String} :
    (∃ l, (l, t0) ∈ M.succ m s ∧ M.stepName l = some n) ↔
      (∃ l, (l, t0) ∈ M.succActs m s ∧ (M.acts[l.act]?).map (·.name) = some n) ∨
      (n = c.a1.name ∧ ∃ l, (l, t0) ∈ M.splitSucc m s 0 0 c.sp c.a1) ∨
      (n = c.a2.name ∧ ∃ l, (l, t0) ∈ M.splitSucc m s 0 1 c.sp c.a2) := by
  have h0 : c.sp.steps[0]? = some c.a1 := by rw [c.hsteps]; rfl
  have h1 : c.sp.steps[1]? = some c.a2 := by rw [c.hsteps]; rfl
  constructor
  · rintro ⟨l, hl, hn⟩
    rcases c.mem_succ.mp hl with h | h | h
    · exact Or.inl ⟨l, h, by rw [← c.stepName_acts h]; exact hn⟩
    · rw [c.stepName_split h, h0] at hn
      exact Or.inr (Or.inl ⟨(Option.some.inj hn).symm, l, h⟩)
    · rw [c.stepName_split h, h1] at hn
      exact Or.inr (Or.inr ⟨(Option.some.inj hn).symm, l, h⟩)
  · rintro (⟨l, h, hn⟩ | ⟨rfl, l, h⟩ | ⟨rfl, l, h⟩)
    · exact ⟨l, c.mem_succ.mpr (Or.inl h), by rw [c.stepName_acts h]; exact hn⟩
    · exact ⟨l, c.mem_succ.mpr (Or.inr (Or.inl h)), by rw [c.stepName_split h, h0]; rfl⟩
    · exact ⟨l, c.mem_succ.mpr (Or.inr (Or.inr h)), by rw [c.stepName_split h, h1]; rfl⟩

/-- A built action steps as the model's steps by its name. -/
theorem SCtx.step_named (c : SCtx M T β) {s : State} (hI : c.Inv s) {b : Action}
    (hb : b ∈ T.acts) (t : Built.State) :
    t ∈ stepOf T b (c.enc s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ β.intMax s ∧ M.stepName l = some b.name) ∧ t = c.enc t0 := by
  simp only [c.named_iff]
  have hnot : ∀ {t0 : State} {n : String}, n = c.a1.name ∨ n = c.a2.name →
      ¬ ∃ l, (l, t0) ∈ M.succActs β.intMax s ∧ (M.acts[l.act]?).map (·.name) = some n := by
    rintro t0 n hn ⟨l, -, hl⟩
    cases hj : M.acts[l.act]? with
    | none => rw [hj] at hl; cases hl
    | some a =>
      rw [hj] at hl
      have := c.name_acts_ne hj
      simp only [Option.map_some, Option.some.injEq] at hl
      rcases hn with rfl | rfl
      · exact this.1 hl
      · exact this.2 hl
  by_cases h1 : b.name = c.a1.name
  · have hbb : b = c.b1 := by
      have := find?_name (name := (·.name)) c.tnames hb
      rw [h1, c.hb1] at this
      exact (Option.some.inj this).symm
    subst hbb
    rw [c.step_b1 hI]
    constructor
    · rintro ⟨t0, hl, rfl⟩; exact ⟨t0, Or.inr (Or.inl ⟨h1, hl⟩), rfl⟩
    · rintro ⟨t0, h | ⟨-, hl⟩ | ⟨h2, -⟩, rfl⟩
      · exact absurd h (hnot (Or.inl h1))
      · exact ⟨t0, hl, rfl⟩
      · exact absurd (h1.symm.trans h2) c.name12
  by_cases h2 : b.name = c.a2.name
  · have hbb : b = c.b2 := by
      have := find?_name (name := (·.name)) c.tnames hb
      rw [h2, c.hb2] at this
      exact (Option.some.inj this).symm
    subst hbb
    rw [c.step_b2 hI]
    constructor
    · rintro ⟨t0, hl, rfl⟩; exact ⟨t0, Or.inr (Or.inr ⟨h2, hl⟩), rfl⟩
    · rintro ⟨t0, h | ⟨h1', -⟩ | ⟨-, hl⟩, rfl⟩
      · exact absurd h (hnot (Or.inr h2))
      · exact absurd (h1'.symm.trans h2) c.name12
      · exact ⟨t0, hl, rfl⟩
  rw [c.step_ord hI hb h1 h2]
  constructor
  · rintro ⟨t0, hl, rfl⟩; exact ⟨t0, Or.inl hl, rfl⟩
  · rintro ⟨t0, hl | ⟨h, -⟩ | ⟨h, -⟩, rfl⟩
    · exact ⟨t0, hl, rfl⟩
    · exact absurd h h1
    · exact absurd h h2

/-- Some built action has the name of each step of the model. -/
theorem SCtx.built_of_named (c : SCtx M T β) {m : Nat} {s t0 : State} {n : String}
    (h : ∃ l, (l, t0) ∈ M.succ m s ∧ M.stepName l = some n) :
    ∃ b ∈ T.acts, b.name = n := by
  have hfind : ∀ {a : Act} {b : Action}, T.acts.find? (·.name == a.name) = some b →
      b ∈ T.acts ∧ b.name = a.name := fun hf =>
    ⟨List.mem_of_find?_eq_some hf, by simpa using List.find?_some hf⟩
  rcases c.named_iff.mp h with ⟨l, -, hn⟩ | ⟨rfl, -⟩ | ⟨rfl, -⟩
  · cases hj : M.acts[l.act]? with
    | none => rw [hj] at hn; cases hn
    | some a =>
      rw [hj] at hn
      obtain ⟨b, hf, -⟩ := c.ok (c.acts_mem (List.mem_of_getElem? hj))
      obtain ⟨hb, hbn⟩ := hfind hf
      exact ⟨b, hb, hbn.trans (by simpa using hn)⟩
  · exact ⟨c.b1, hfind c.hb1⟩
  · exact ⟨c.b2, hfind c.hb2⟩

/-- The built initial states are the encodings of the model's. -/
theorem SCtx.inits_enc (c : SCtx M T β) (t : Built.State) :
    t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = c.enc s := by
  obtain ⟨enA, henA⟩ := ent_of_bent c.hbA
  obtain ⟨eA, heA⟩ := ent_of_actOk1 c.ok1
  have hmA := ment_of_bent c.checked.mnames c.hbA
  have hcol : ∀ s ∈ M.inits β, runCol c.a1.ent s = List.replicate enA.slots 0 := by
    intro s hs
    have hI := c.inv_init hs
    have hr := init_runs hs
    rw [List.eq_replicate_iff]
    refine ⟨?_, ?_⟩
    · rw [length_runCol, ← length_rows_erase]
      exact (hI.1 c.bA enA c.a1.ent eA henA hmA heA).2.1
    · intro x hx
      obtain ⟨r, hr', rfl⟩ := List.mem_map.mp hx
      simp [Row.run, hr _ r hr']
  rw [c.inits henA, List.mem_map]
  constructor
  · rintro ⟨t0, ht0, rfl⟩
    obtain ⟨s, hs, rfl⟩ := (inits_enc1 c.hc1 t0).mp ht0
    rw [inits_MS] at hs
    exact ⟨s, hs, by rw [SCtx.enc, hcol s hs]⟩
  · rintro ⟨s, hs, rfl⟩
    exact ⟨_, (inits_enc1 c.hc1 _).mpr ⟨s, by rw [inits_MS]; exact hs, rfl⟩,
      by rw [SCtx.enc, hcol s hs]⟩

/-- The theorem for a split use case, in the context `checkS` gives. -/
theorem SCtx.sound (c : SCtx M T β) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = c.enc s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (c.enc s) n t ↔ ∃ t0, (namedLtsS M β).step s n t0 ∧ t = c.enc t0) := by
  have hstep : ∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (c.enc s) n t ↔ ∃ t0, (namedLtsS M β).step s n t0 ∧ t = c.enc t0 := by
    intro s hs n t
    have hI := c.inv_reach hs
    simp only [builtLts, namedLtsS]
    constructor
    · rintro ⟨j, b, hb, rfl, hj⟩
      obtain ⟨b', hb', ht⟩ := (mem_succ_iff _ j t).mp hj
      rw [hb] at hb'; cases hb'
      exact (c.step_named hI (List.mem_of_getElem? hb) t).mp ht
    · rintro ⟨t0, hn, rfl⟩
      obtain ⟨b, hb, rfl⟩ := c.built_of_named hn
      obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp hb
      exact ⟨j, b, hj, rfl, (mem_succ_iff _ j _).mpr
        ⟨b, hj, (c.step_named hI hb _).mpr ⟨t0, hn, rfl⟩⟩⟩
  refine ⟨fun t => ⟨fun h => ?_, fun ⟨s, hs, ht⟩ => ?_⟩, hstep⟩
  · induction h with
    | init h =>
      obtain ⟨s, hs, rfl⟩ := (c.inits_enc _).mp h
      exact ⟨s, LTS.Reach.init hs, rfl⟩
    | step _ hst ih =>
      obtain ⟨s, hs, rfl⟩ := ih
      obtain ⟨t0, ⟨l, hl, -⟩, rfl⟩ := (hstep s hs _ _).mp hst
      exact ⟨t0, LTS.Reach.step hs (show (M.lts β).step s l t0 from hl), rfl⟩
  · subst ht
    induction hs with
    | init h => exact LTS.Reach.init ((c.inits_enc _).mpr ⟨_, h, rfl⟩)
    | @step s0 l t0 hs hst ih =>
      have hn : ∃ n, M.stepName l = some n := by
        rcases c.mem_succ.mp hst with h | h | h
        · rw [c.stepName_acts h]
          obtain ⟨a, ha, -⟩ := (c.succActs_iff l.act).mp ⟨l, h, rfl⟩
          exact ⟨a.name, by rw [ha]; rfl⟩
        · rw [c.stepName_split h, c.hsteps]; exact ⟨_, rfl⟩
        · rw [c.stepName_split h, c.hsteps]; exact ⟨_, rfl⟩
      obtain ⟨n, hn⟩ := hn
      exact LTS.Reach.step (ih ⟨s0, hs, rfl⟩) ((hstep s0 hs n _).mpr ⟨t0, ⟨l, hst, hn⟩, rfl⟩)

/-! ## One to one on the reachable states -/

theorem eq_of_erase {A : Nat} {s s' : State} (hR : RunInv A s) (hR' : RunInv A s')
    (he : eraseS s = eraseS s') (hc : runCol A s = runCol A s') : s = s' := by
  have hlen : s.length = s'.length := by
    have := congrArg List.length he; simpa [eraseS] using this
  apply List.ext_getElem hlen
  intro e h1 h2
  have hr1 : s[e] = s.rows e := by
    simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h1]
  have hr2 : s'[e] = s'.rows e := by
    simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h2]
  rw [hr1, hr2]
  have hre : (s.rows e).map eraseRow = (s'.rows e).map eraseRow := by
    rw [← rows_erase, ← rows_erase, he]
  have hl2 : (s.rows e).length = (s'.rows e).length := by
    simpa using congrArg List.length hre
  apply List.ext_getElem hl2
  intro k hk hk'
  have hw1 : (s.rows e)[k] = s.row e k := by
    simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hk]
  have hw2 : (s'.rows e)[k] = s'.row e k := by
    simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hk']
  rw [hw1, hw2]
  have hx : eraseRow (s.row e k) = eraseRow (s'.row e k) := by
    rw [← row_erase, ← row_erase, he]
  have hruns : (s.row e k).runs = (s'.row e k).runs := by
    by_cases hA : e = A
    · subst hA
      rw [run_of_runs (hR.runs e k), run_of_runs (hR'.runs e k), ← getD_runCol, ← getD_runCol, hc]
    · rw [hR.ne hA, hR'.ne hA]
  generalize s.row e k = r at hx hruns
  generalize s'.row e k = r' at hx hruns
  cases r; cases r'
  simp_all [eraseRow]

theorem SCtx.length_reach (c : SCtx M T β) {s : State} (h : (M.lts β).Reach s) :
    s.length = M.ents.length := by
  induction h with
  | init h => exact length_init (check1_core1 c.hc1) (by rw [inits_MS]; exact h)
  | @step s0 l t0 _ hst ih =>
    rcases c.mem_succ.mp hst with h | h | h
    · obtain ⟨a, -, e, -, k, -, -, os, -, r, -, rfl⟩ := (c.succActs_iff l.act).mp ⟨l, h, rfl⟩
      simpa [State.put] using ih
    · obtain ⟨e, -, i, -, -, -, os, -, r, -, rfl⟩ :=
        (mem_split0 c.hsteps (c.guards c.mem1) (c.copies c.mem1)).mp ⟨l, h⟩
      simpa [State.put] using ih
    · obtain ⟨e, -, i, -, -, -, os, -, r, -, j, -, -, rfl⟩ :=
        (mem_split1 c.hsteps (c.guards c.mem2) (c.copies c.mem2)).mp ⟨l, h⟩
      simpa [State.put] using ih

theorem SCtx.enc_inj (c : SCtx M T β) {s s' : State} (hs : (M.lts β).Reach s)
    (hs' : (M.lts β).Reach s') (h : c.enc s = c.enc s') : s = s' := by
  have hI := c.inv_reach hs
  have hI' := c.inv_reach hs'
  unfold SCtx.enc at h
  obtain ⟨h1, h2⟩ := List.append_inj h (by rw [c.length_enc1, c.length_enc1])
  apply eq_of_erase hI.2 hI'.2 _ (List.singleton_inj.mp h2)
  rw [← enc1_erase s, ← enc1_erase s'] at h1
  exact enc1_inj c.checked.base hI.1 hI'.1 (by simp [eraseS, c.length_reach hs]; rfl)
    (by simp [eraseS, c.length_reach hs']; rfl) h1

end Steps

/-! ## The theorem -/

/-- The run var of a built system: its first. -/
def runIdx (T : TS) : Nat := (T.vars.findIdx? isRunVar).getD 0

/-- The entity of the first step of a model's first split use case. -/
def splitEnt (M : Model) : Nat := ((M.splits.head?.bind (·.steps.head?)).map (·.ent)).getD 0

/-- The encoding of a model state of `Coreₛ`: `enc1` of the model without the split
(`MS`) in the built system without the run var (`TS0`), with the run column of the first
step's entity appended. -/
def encS (M : Model) (T : TS) (s : State) : Built.State :=
  enc1 (MS M) (TS0 T (runIdx T)) s ++ [runCol (splitEnt M) s]

theorem SCtx.enc_eq {M : Model} {T : TS} {β : Bounds} (c : SCtx M T β) : c.enc = encS M T := by
  funext s
  simp [SCtx.enc, encS, runIdx, splitEnt, c.hidx, c.hspl, c.hsteps]

/-- The soundness of the local check of `Coreₛ`: if `checkS M T β` holds, the built system's
reachable states are the encodings `encS` of the model's, and from each, the built steps by
the action of a name are the encodings of the model's steps by the action of that name, a
split use case's step by its own. -/
theorem checkS_sound {M : Model} {T : TS} {β : Bounds} (h : checkS M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = encS M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (encS M T s) n t ↔
        ∃ t0, (namedLtsS M β).step s n t0 ∧ t = encS M T t0) := by
  obtain ⟨c⟩ := SCtx.of h
  rw [← c.enc_eq]
  exact c.sound

/-- The local check of `Coreₛ` makes `encS` an isomorphism of the reachable graphs:
`checkS_sound`, and `encS` is one to one on the model's reachable states. -/
theorem checkS_iso {M : Model} {T : TS} {β : Bounds} (h : checkS M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = encS M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (encS M T s) n t ↔
        ∃ t0, (namedLtsS M β).step s n t0 ∧ t = encS M T t0) ∧
    (∀ s s', (M.lts β).Reach s → (M.lts β).Reach s' → encS M T s = encS M T s' → s = s') := by
  obtain ⟨c⟩ := SCtx.of h
  refine ⟨(checkS_sound h).1, (checkS_sound h).2, fun s s' hs hs' heq => ?_⟩
  rw [← c.enc_eq] at heq
  exact c.enc_inj hs hs' heq

end RdraIsh.Deep
