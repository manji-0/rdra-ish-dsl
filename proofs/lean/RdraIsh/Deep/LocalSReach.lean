import RdraIsh.Deep.LocalSSound
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The reachable graphs of split use cases of any number of steps

docs/design/lean-deep-compile.md, "Split use cases". The encoding `encS` of a model state is
`enc1` of the model without the split in the built system without the run vars, with a run
column per step but the last appended: the run marks of that step's entity. A reachable state's
rows carry no run mark but on the entities of the steps but the last, where a row that is not
absent may carry one mark (`RunInvK`).
-/

namespace RdraIsh.Deep

/-! ## Rows and run columns -/

theorem trimZeros_zero : trimZeros [0] = [] := rfl

theorem eraseRow_setRun (r : Row) (u v : Nat) : eraseRow (r.setRun u v) = eraseRow r := rfl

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

/-! ## Built actions by name -/

section Ctx

variable {M : Model} {T : TS} {β : Bounds}

theorem ent_of_actOk1 {M : Model} {T : TS} {m : Nat} {a : Act} {b : Built.Action}
    (h : actOk1 M T m a b = true) : ∃ e, M.ents[a.ent]? = some e := by
  unfold actOk1 at h
  cases he : M.ents[a.ent]? with
  | none => simp [he] at h
  | some e => exact ⟨e, rfl⟩

end Ctx

/-! ## A step's row -/

theorem post_ne_absent {a : Act} {s : State} {k : Nat} (hk : k ∈ a.slots s) {m : Nat} {e : Ent}
    {hl : Row → Guard → Bool} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e hl pv os (s.row a.ent k)) : r.ex ≠ .absent := by
  obtain ⟨hc, hu, hd⟩ := Act.post_shape hr
  have hex := (Act.ex_of_mem_slots hk).2
  cases hkind : a.kind with
  | create => simp [(hc hkind).1]
  | update => simp [(hu hkind).1, hex, hkind]
  | delete => simp [hd hkind]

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

/-! ## Names and bindings -/

section Steps

variable {M : Model} {T : TS} {β : Bounds}

theorem name_inj {l : List Act} (hn : (l.map (·.name)).Nodup' = true) {a a' : Act} (ha : a ∈ l)
    (ha' : a' ∈ l) (h : a.name = a'.name) : a = a' := by
  have h1 := find?_name (name := (·.name)) hn ha
  have h2 := find?_name (name := (·.name)) hn ha'
  rw [← h] at h2
  rw [h1] at h2
  exact Option.some.inj h2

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

/-! ## The initial states -/

theorem inits_MS (M : Model) (β : Bounds) : (MS M).inits β = M.inits β := by
  have hc : (MS M).created = M.created := by
    funext i
    simp [Model.created, Model.allActs, MS]
  have hst : (MS M).starts = M.starts := by
    funext β e i k
    simp only [Model.starts, hc]
  simp only [Model.inits, Model.startVals, hst, hc]
  rfl


theorem cartesian_append_single {α : Type} (c : α) :
    ∀ (L : List (List α)), cartesian (L ++ [[c]]) = (cartesian L).map (· ++ [c])
  | [] => by simp [cartesian]
  | xs :: L => by
    simp only [List.cons_append, cartesian, cartesian_append_single c L, List.map_flatMap,
      List.map_map]
    rfl

end Steps

/-! ## Run marks -/

/-- A row carries no run mark, or one. -/
def Runs01 (r : Row) : Prop := r.runs = [] ∨ ∃ v, v ≠ 0 ∧ r.runs = [v]

/-- The run marks of a state: none but on the entities `E`, where a row that is not absent may
carry one mark. -/
def RunInvK (E : List Nat) (s : State) : Prop :=
  ∀ e, ∀ r ∈ s.rows e, (r.ex = .absent → r.runs = []) ∧
    (r.runs = [] ∨ (e ∈ E ∧ ∃ v, v ≠ 0 ∧ r.runs = [v]))

theorem RunInvK.row {E : List Nat} {s : State} (h : RunInvK E s) (e k : Nat) :
    ((s.row e k).ex = .absent → (s.row e k).runs = []) ∧
      ((s.row e k).runs = [] ∨ (e ∈ E ∧ ∃ v, v ≠ 0 ∧ (s.row e k).runs = [v])) := by
  unfold State.row
  rw [List.getD_eq_getElem?_getD]
  cases hk : (s.rows e)[k]? with
  | none => simp
  | some r => exact h e r (List.mem_of_getElem? hk)

theorem RunInvK.runs {E : List Nat} {s : State} (h : RunInvK E s) (e k : Nat) :
    Runs01 (s.row e k) := by
  rcases (h.row e k).2 with h | ⟨-, h⟩
  · exact Or.inl h
  · exact Or.inr h

theorem RunInvK.ne {E : List Nat} {s : State} (h : RunInvK E s) {e : Nat} (he : e ∉ E)
    (k : Nat) : (s.row e k).runs = [] := by
  rcases (h.row e k).2 with h | ⟨h, -⟩
  · exact h
  · exact absurd h he

theorem trimZeros_single (v : Nat) : trimZeros [v] = if v = 0 then [] else [v] := by
  cases v <;> simp [trimZeros]

theorem setRun_runsK {r : Row} (h : Runs01 r) (v : Nat) :
    (r.setRun 0 v).runs = if v = 0 then [] else [v] := by
  rw [← trimZeros_single]
  rcases h with h | ⟨w, -, h⟩ <;> simp [Row.setRun, h]

theorem setRun_runK {r : Row} (h : Runs01 r) (v : Nat) : (r.setRun 0 v).run 0 = v := by
  simp only [Row.run, setRun_runsK h]
  split <;> simp_all

theorem runs01_setRun {r : Row} (h : Runs01 r) (v : Nat) : Runs01 (r.setRun 0 v) := by
  unfold Runs01
  rw [setRun_runsK h]
  split
  · exact Or.inl rfl
  · exact Or.inr ⟨v, by assumption, rfl⟩

theorem run_eq_runs {r : Row} (h : Runs01 r) :
    r.runs = if r.run 0 = 0 then [] else [r.run 0] := by
  rcases h with h | ⟨w, hw, h⟩
  · simp [Row.run, h]
  · simp [Row.run, h, hw]

theorem RunInvK.put {E : List Nat} {s : State} (h : RunInvK E s) {e i : Nat} {r : Row}
    (h1 : r.ex = .absent → r.runs = []) (h2 : r.runs = [] ∨ (e ∈ E ∧ ∃ v, v ≠ 0 ∧ r.runs = [v])) :
    RunInvK E (s.put e i r) := by
  intro e' x hx
  rcases mem_rows_put hx with hx | ⟨rfl, rfl⟩
  · exact h e' x hx
  · exact ⟨h1, h2⟩

/-- A step's row keeps its run marks, but a created one, which had none. -/
theorem post_runs_eqK {E : List Nat} {s : State} (hR : RunInvK E s) {a : Act} {k : Nat}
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

theorem RunInvK.post {E : List Nat} {s : State} (hR : RunInvK E s) {a : Act} {k : Nat}
    (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) : RunInvK E (s.put a.ent k r) := by
  have hrun := post_runs_eqK hR hk hcp hr
  apply hR.put
  · intro h; exact absurd h (post_ne_absent hk hr)
  · rw [hrun]; exact (hR.row a.ent k).2

theorem runs01_post {E : List Nat} {s : State} (hR : RunInvK E s) {a : Act} {k : Nat}
    (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) : Runs01 r := by
  unfold Runs01
  rw [post_runs_eqK hR hk hcp hr]
  exact hR.runs a.ent k

theorem runCol_postK {E : List Nat} {s : State} (hR : RunInvK E s) {a : Act} {k : Nat}
    (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) (A : Nat) :
    runCol A (s.put a.ent k r) = runCol A s := by
  by_cases hA : a.ent = A
  · rw [← hA, runCol_put]
    have hrun : r.run 0 = (s.row a.ent k).run 0 := by
      simp only [Row.run, post_runs_eqK hR hk hcp hr]
    rw [hrun, ← getD_runCol]
    have hkl : k < (runCol a.ent s).length := by
      rw [length_runCol]; exact (Act.ex_of_mem_slots hk).1
    rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hkl, Option.getD_some,
      List.set_getElem_self]
  · exact runCol_put_ne hA

/-! ## The rows a step binds as earlier -/

theorem markRows_cons (v : Nat) (x j : Nat) (bound : List (Nat × Nat)) (t : State) :
    markRows v ((x, j) :: bound) t = markRows v bound (t.put x j ((t.row x j).setRun 0 v)) := rfl

theorem markRows_erase (v : Nat) :
    ∀ (bound : List (Nat × Nat)) (t : State), (∀ p ∈ bound, p.2 < (t.rows p.1).length) →
      eraseS (markRows v bound t) = eraseS t
  | [], _, _ => rfl
  | (x, j) :: bound, t, h => by
    rw [markRows_cons, markRows_erase v bound _ fun p hp => by
      rw [State.length_rows_put]; exact h p (List.mem_cons_of_mem _ hp)]
    have hj : j < ((eraseS t).rows x).length := by
      rw [length_rows_erase]; exact h (x, j) (List.mem_cons_self ..)
    rw [put_erase, eraseRow_setRun, ← row_erase, put_row_self hj]

theorem rows_markRows_ne (v : Nat) {y : Nat} :
    ∀ (bound : List (Nat × Nat)) (t : State), y ∉ bound.map (·.1) →
      (markRows v bound t).rows y = t.rows y
  | [], _, _ => rfl
  | (x, j) :: bound, t, h => by
    simp only [List.map_cons, List.mem_cons, not_or] at h
    rw [markRows_cons, rows_markRows_ne v bound _ h.2, rows_put_ne (Ne.symm h.1)]

theorem row_markRows_ne (v : Nat) {y : Nat} (bound : List (Nat × Nat)) (t : State)
    (h : y ∉ bound.map (·.1)) (j : Nat) : (markRows v bound t).row y j = t.row y j := by
  simp only [State.row, rows_markRows_ne v bound t h]

theorem nodup'_cons_iff {x : Nat} {xs : List Nat} :
    (x :: xs).Nodup' = true ↔ x ∉ xs ∧ xs.Nodup' = true := by
  simp [List.Nodup', List.contains_eq_mem]

/-- The run column of an entity a step binds as earlier, at slot `j`. -/
theorem runCol_markRows (v : Nat) {y j : Nat} :
    ∀ (bound : List (Nat × Nat)) (t : State), (bound.map (·.1)).Nodup' = true → (y, j) ∈ bound →
      runCol y (markRows v bound t) = (runCol y t).set j (((t.row y j).setRun 0 v).run 0)
  | [], _, _, h => by simp at h
  | (x, j') :: bound, t, hnd, h => by
    simp only [List.map_cons] at hnd
    obtain ⟨hx, hnd⟩ := nodup'_cons_iff.mp hnd
    rw [markRows_cons]
    rcases List.mem_cons.mp h with h | h
    · simp only [Prod.mk.injEq] at h
      obtain ⟨rfl, rfl⟩ := h
      simp only [runCol, rows_markRows_ne v bound _ hx]
      rw [rows_put_same, List.map_set]
    · have hy : y ∈ bound.map (·.1) := List.mem_map.mpr ⟨_, h, rfl⟩
      have hxy : x ≠ y := fun he => hx (he ▸ hy)
      rw [runCol_markRows v bound _ hnd h, runCol_put_ne hxy,
        State.row_put_other _ _ _ _ _ _ (Or.inl (Ne.symm hxy))]

theorem runCol_markRows_ne (v : Nat) {y : Nat} (bound : List (Nat × Nat)) (t : State)
    (h : y ∉ bound.map (·.1)) : runCol y (markRows v bound t) = runCol y t := by
  simp only [runCol, rows_markRows_ne v bound t h]

/-- The run marks after a step marks the rows it binds as earlier. -/
theorem RunInvK.markRows {E : List Nat} (v : Nat) :
    ∀ (bound : List (Nat × Nat)) {t : State}, RunInvK E t → (bound.map (·.1)).Nodup' = true →
      (∀ p ∈ bound, p.1 ∈ E ∧ (t.row p.1 p.2).run 0 ≠ 0) → RunInvK E (markRows v bound t)
  | [], _, h, _, _ => h
  | (x, j) :: bound, t, hR, hnd, hb => by
    simp only [List.map_cons] at hnd
    obtain ⟨hx, hnd⟩ := nodup'_cons_iff.mp hnd
    rw [markRows_cons]
    obtain ⟨hxE, hrun⟩ := hb (x, j) (List.mem_cons_self ..)
    have h01 := hR.runs x j
    have hR' : RunInvK E (t.put x j ((t.row x j).setRun 0 v)) := by
      apply hR.put
      · intro hab
        have : (t.row x j).ex = .absent := hab
        have := (hR.row x j).1 this
        simp [Row.run, this] at hrun
      · rw [setRun_runsK h01]
        split
        · exact Or.inl rfl
        · exact Or.inr ⟨hxE, v, by assumption, rfl⟩
    apply RunInvK.markRows v bound hR' hnd
    intro p hp
    obtain ⟨hpE, hpr⟩ := hb p (List.mem_cons_of_mem _ hp)
    have hpx : p.1 ≠ x := fun he => hx (he ▸ List.mem_map.mpr ⟨p, hp, rfl⟩)
    exact ⟨hpE, by rw [State.row_put_other _ _ _ _ _ _ (Or.inl hpx)]; exact hpr⟩

/-! ## The context of a split use case -/

section Ctx

variable {M : Model} {T : TS} {β : Bounds}

/-- The entities with a run var: those of the steps but the last. -/
def SCtx.runEnts (c : SCtx M T β) : List Nat := (c.sp.steps.take (c.k - 1)).map (·.ent)

/-- The run columns of a model state. -/
def SCtx.cols (c : SCtx M T β) (s : State) : List (List Nat) := c.runEnts.map (runCol · s)

/-- The encoding of a model state: `enc1` of the model without the split in the built system
without the run vars, and the run columns. -/
def SCtx.enc (c : SCtx M T β) (s : State) : Built.State :=
  enc1 (MS M) (TSk T c.r0) s ++ c.cols s

/-- The invariant of a split use case: `Inv1` of the model without the split, of the rows
without their run marks; and `RunInvK`. -/
def SCtx.Inv (c : SCtx M T β) (s : State) : Prop :=
  Inv1 (MS M) (TSk T c.r0) β.intMax (eraseS s) ∧ RunInvK c.runEnts s

theorem SCtx.checked (c : SCtx M T β) : Checked1 (MS M) (TSk T c.r0) β := Checked1.of c.hc1

theorem SCtx.core (c : SCtx M T β) : Core1 (MS M) := c.checked.core

theorem SCtx.acts_MS (c : SCtx M T β) : (MS M).acts = M.acts ++ c.sp.steps := by
  simp [MS, c.hspl]

theorem SCtx.idx (c : SCtx M T β) (n : Nat) :
    (MS M).acts[M.acts.length + n]? = c.sp.steps[n]? := by
  rw [c.acts_MS, List.getElem?_append_right (by omega)]
  simp

theorem SCtx.mem_step (c : SCtx M T β) {n : Nat} {a : Act} (h : c.sp.steps[n]? = some a) :
    a ∈ (MS M).acts := List.mem_of_getElem? (by rw [c.idx]; exact h)

theorem SCtx.acts_mem (c : SCtx M T β) {a : Act} (ha : a ∈ M.acts) : a ∈ (MS M).acts := by
  rw [c.acts_MS]; exact List.mem_append_left _ ha

theorem SCtx.guards (c : SCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [] := c.core.guards a ha

theorem SCtx.copies (c : SCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none := c.core.copies a ha

theorem SCtx.length_enc1 (c : SCtx M T β) (s : State) :
    (enc1 (MS M) (TSk T c.r0) s).length = c.r0 := by
  simp only [enc1, zmap_length, enc_length, TSk, List.length_take]
  have := c.run.le
  omega

theorem find?_TSk (r0 : Nat) (T : TS) (n : String) :
    (TSk T r0).acts.find? (·.name == n) = (T.acts.find? (·.name == n)).map (stripRunK r0) := by
  simp only [TSk, List.find?_map]
  rfl

/-- The built action of a model action without the split, without the run vars. -/
theorem SCtx.ok (c : SCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∃ b, T.acts.find? (·.name == a.name) = some b ∧
      actOk1 (MS M) (TSk T c.r0) β.intMax a (stripRunK c.r0 b) = true := by
  obtain ⟨b0, hf, hab⟩ := c.checked.acts a ha
  rw [find?_TSk] at hf
  cases hf' : T.acts.find? (·.name == a.name) with
  | none => rw [hf'] at hf; cases hf
  | some b =>
    rw [hf'] at hf
    cases hf
    exact ⟨b, rfl, hab⟩

/-- A successor of the model is a use case's or one of the split's steps'. -/
theorem SCtx.mem_succ (c : SCtx M T β) {m : Nat} {s t : State} {l : Label} :
    (l, t) ∈ M.succ m s ↔ (l, t) ∈ M.succActs m s ∨
      ∃ n a, c.sp.steps[n]? = some a ∧ (l, t) ∈ M.splitSucc m s 0 n c.sp a := by
  unfold Model.succ
  rw [c.hspl]
  simp only [List.mem_append, List.zipIdx_cons, List.zipIdx_nil, List.flatMap_cons,
    List.flatMap_nil, List.append_nil, List.mem_flatMap, Prod.exists,
    List.mem_zipIdx_iff_getElem?, Nat.zero_add]
  constructor
  · rintro (h | ⟨a, n, hn, h⟩)
    · exact Or.inl h
    · exact Or.inr ⟨n, a, hn, h⟩
  · rintro (h | ⟨n, a, hn, h⟩)
    · exact Or.inl h
    · exact Or.inr ⟨a, n, hn, h⟩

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

/-- `Inv1` of the rows without their run marks holds after a step of the model without the
split. -/
theorem SCtx.inv_erase (c : SCtx M T β) {s : State}
    (hI : Inv1 (MS M) (TSk T c.r0) β.intMax (eraseS s)) {j : Nat} {a : Act}
    (hj : (MS M).acts[j]? = some a) {e : Ent} (he : M.ents[a.ent]? = some e) {k : Nat}
    (hk : k ∈ a.slots s) (hd : a.kind = .delete → M.deleteOk s a.ent k = true)
    {os : List (Option Nat)} (hos : os ∈ a.ownerChoices e s) {r : Row}
    (hr : r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k)) :
    Inv1 (MS M) (TSk T c.r0) β.intMax (eraseS (s.put a.ent k r)) := by
  have hcp := c.copies (List.mem_of_getElem? hj)
  obtain ⟨l, hl, -⟩ := (succ_core1_label c.core (m := β.intMax) (s := eraseS s)
    (t := eraseS (s.put a.ent k r)) j).mpr
    ⟨a, hj, e, he, k, by rw [slots_erase]; exact hk, by rw [deleteOk_erase]; exact hd, os,
      by rw [ownerChoices_erase]; exact hos, eraseRow r,
      by rw [row_erase]; exact (post_erase hcp _ _).mpr ⟨r, hr, rfl⟩, put_erase _ _ _ _⟩
  exact inv_succ1 c.checked.base hI hl

theorem SCtx.cols_post (c : SCtx M T β) {s : State} (hR : RunInvK c.runEnts s) {a : Act}
    {k : Nat} (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none)
    {m : Nat} {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) :
    c.cols (s.put a.ent k r) = c.cols s := by
  simp only [SCtx.cols, runCol_postK hR hk hcp hr]

theorem SCtx.tnames (c : SCtx M T β) : (T.acts.map (·.name)).Nodup' = true := by
  have := c.checked.anames
  simpa [TSk, List.map_map, Function.comp_def, stripRunK] using this

/-- A built action that is no step's. -/
theorem SCtx.other (c : SCtx M T β) {b : Action} (hb : b ∈ T.acts)
    (hn : ∀ a ∈ c.sp.steps, b.name ≠ a.name) :
    (∀ g ∈ b.guards, g.readsFrom c.r0 = false) ∧ (∀ x ∈ b.effects, x.runFrom c.r0 = false) ∧
      ∀ p ∈ b.params, notEarlier p = true := by
  have ho := (List.all_eq_true.mp c.hother) b hb
  have hany : c.sp.steps.any (·.name == b.name) = false := by
    simp only [List.any_eq_false, beq_iff_eq]
    exact fun a ha he => hn a ha he.symm
  simp only [hany, Bool.false_or, Bool.and_eq_true, List.all_eq_true, Bool.not_eq_true'] at ho
  exact ⟨ho.1.1, ho.1.2, ho.2⟩

theorem SCtx.strip_other (c : SCtx M T β) {b : Action} (hb : b ∈ T.acts)
    (hn : ∀ a ∈ c.sp.steps, b.name ≠ a.name) : stripRunK c.r0 b = b := by
  obtain ⟨hg, he, hp⟩ := c.other hb hn
  cases b with
  | mk name params guards effects =>
  simp only [stripRunK] at *
  congr 1
  · exact List.filter_eq_self.mpr fun p hp' => hp p hp'
  · exact List.filter_eq_self.mpr (fun g hg' => by simp [hg g hg'])
  · exact List.filter_eq_self.mpr (fun x hx => by simp [he x hx])

/-- A built action that is no step's steps as itself without the run vars, the run columns
kept. -/
theorem SCtx.step_other (c : SCtx M T β) {b : Action} (hb : b ∈ T.acts)
    (hn : ∀ a ∈ c.sp.steps, b.name ≠ a.name) {S0 : Built.State} (hl : S0.length = c.r0)
    (Rs : List (List Nat)) (t : Built.State) :
    t ∈ stepOf T b (S0 ++ Rs) ↔ ∃ t0 ∈ stepOf (TSk T c.r0) b S0, t = t0 ++ Rs := by
  obtain ⟨hg, he, -⟩ := c.other hb hn
  have hA : RunAssignsK c.r0 b.effects := by
    intro x hx hxv
    rw [he x hx] at hxv; cases hxv
  have hfe : b.effects.filter (!·.runFrom c.r0) = b.effects :=
    List.filter_eq_self.mpr fun x hx => by simp [he x hx]
  have hR : ∀ bd, runsAfterK c.r0 bd b.effects Rs = Rs := by
    intro bd
    rw [runsAfterK_filter, List.filter_eq_nil_iff.mpr fun x hx hxv => by
      rw [he x hx] at hxv; cases hxv]
    rfl
  simp only [stepOf, List.mem_flatMap, bindings_appK c.run hl]
  constructor
  · rintro ⟨bd, hbd, ht⟩
    obtain ⟨hte, htg⟩ := List.mem_filter.mp ht
    rw [effects_appK c.run hl Rs hA, hfe, hR] at hte
    obtain ⟨t0, ht0, rfl⟩ := List.mem_map.mp hte
    have htl : t0.length = c.r0 := (length_effects ht0).trans hl
    refine ⟨t0, ⟨bd, hbd, List.mem_filter.mpr ⟨ht0, ?_⟩⟩, rfl⟩
    rw [← htg]
    apply all_congr_mem'
    intro g hgm
    exact (eval_appK c.run hl htl Rs Rs (hg g hgm)).symm
  · rintro ⟨t0, ⟨bd, hbd, ht0⟩, rfl⟩
    obtain ⟨ht0e, ht0g⟩ := List.mem_filter.mp ht0
    have htl : t0.length = c.r0 := (length_effects ht0e).trans hl
    refine ⟨bd, hbd, List.mem_filter.mpr ⟨?_, ?_⟩⟩
    · rw [effects_appK c.run hl Rs hA, hfe, hR]
      exact List.mem_map_of_mem ht0e
    · rw [← ht0g]
      apply all_congr_mem'
      intro g hgm
      exact eval_appK c.run hl htl Rs Rs (hg g hgm)

/-- An ordinary built action steps as the use case of its name. -/
theorem SCtx.step_ord (c : SCtx M T β) {s : State} (hI : c.Inv s) {b : Action}
    (hb : b ∈ T.acts) (hn : ∀ a ∈ c.sp.steps, b.name ≠ a.name) (t : Built.State) :
    t ∈ stepOf T b (c.enc s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succActs β.intMax s ∧ (M.acts[l.act]?).map (·.name) = some b.name) ∧
        t = c.enc t0 := by
  have hsb := c.strip_other hb hn
  have hb0 : b ∈ (TSk T c.r0).acts := List.mem_map.mpr ⟨b, hb, hsb⟩
  obtain ⟨a, ha, han⟩ := c.checked.named b hb0
  have haM : a ∈ M.acts := by
    rw [c.acts_MS, List.mem_append] at ha
    rcases ha with ha | ha
    · exact ha
    · exact absurd han.symm (hn a ha)
  obtain ⟨b', hf, hab⟩ := c.ok ha
  have hfb : T.acts.find? (·.name == a.name) = some b := by
    rw [han]; exact find?_name (name := (·.name)) c.tnames hb
  rw [hfb] at hf; cases hf
  rw [hsb] at hab
  obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp haM
  have hcp := c.copies ha
  unfold SCtx.enc
  rw [c.step_other hb hn (c.length_enc1 s) _ t]
  simp only [act_erase c.checked.base hI.1 ha hab]
  constructor
  · rintro ⟨_, ⟨e, he, k, hk, hd, os, hos, r, hr, rfl⟩, rfl⟩
    refine ⟨s.put a.ent k r, ?_, by rw [c.cols_post hI.2 hk hcp hr]⟩
    obtain ⟨l, hl, hla⟩ := (c.succActs_iff j).mpr ⟨a, hj, e, he, k, hk, hd, os, hos, r, hr, rfl⟩
    exact ⟨l, hl, by rw [hla, hj]; simp [han]⟩
  · rintro ⟨t0, ⟨l, hl, hn'⟩, rfl⟩
    obtain ⟨a', hj', e, he, k, hk, hd, os, hos, r, hr, rfl⟩ :=
      (c.succActs_iff l.act).mp ⟨l, hl, rfl⟩
    have : a' = a := by
      rw [hj'] at hn'
      simp only [Option.map_some, Option.some.injEq] at hn'
      exact name_inj c.hnames (c.acts_mem (List.mem_of_getElem? hj')) ha (hn'.trans han.symm)
    subst this
    exact ⟨_, ⟨e, he, k, hk, hd, os, hos, r, hr, rfl⟩, by rw [c.cols_post hI.2 hk hcp hr]⟩

end Ctx

/-! ## The run columns after a split step -/

theorem length_setCol (Rs : List (List Nat)) (i k x : Nat) : (setCol Rs i k x).length = Rs.length := by
  simp [setCol]

theorem getD_setCol (Rs : List (List Nat)) (i k x c : Nat) :
    (setCol Rs i k x).getD c [] = if c = i then (Rs.getD i []).set k x else Rs.getD c [] := by
  simp only [setCol, List.getD_eq_getElem?_getD, List.getElem?_set]
  by_cases hc : c = i
  · subst hc
    by_cases hl : c < Rs.length
    · simp [hl]
    · simp [hl, List.getElem?_eq_none (by omega : Rs.length ≤ c)]
  · have : i ≠ c := Ne.symm hc
    simp [this, hc]

theorem length_specFold (r0 : Nat) (P : List Nat) :
    ∀ (specs : List (Nat × Nat × Nat)) (Rs : List (List Nat)),
      (specFold r0 P specs Rs).length = Rs.length
  | [], _ => rfl
  | (v, p, y) :: specs, Rs => by
    simp only [specFold, List.foldl_cons] at *
    rw [show List.foldl (fun Rs (x : Nat × Nat × Nat) => setCol Rs (x.1 - r0) (P.getD x.2.1 0) x.2.2)
      (setCol Rs (v - r0) (P.getD p 0) y) specs = specFold r0 P specs _ from rfl,
      length_specFold r0 P specs, length_setCol]

/-- A column of the run columns after run assignments, each of a distinct run var. -/
theorem getD_specFold (r0 : Nat) (P : List Nat) (c : Nat) :
    ∀ (specs : List (Nat × Nat × Nat)) (Rs : List (List Nat)),
      (∀ sp ∈ specs, r0 ≤ sp.1) → (specs.map (·.1)).Nodup' = true →
      (specFold r0 P specs Rs).getD c [] =
        match specs.find? (·.1 == r0 + c) with
        | some (_, p, y) => (Rs.getD c []).set (P.getD p 0) y
        | none => Rs.getD c []
  | [], _, _, _ => rfl
  | (v, p, y) :: specs, Rs, hv, hnd => by
    simp only [List.map_cons] at hnd
    obtain ⟨hx, hnd⟩ := nodup'_cons_iff.mp hnd
    have hv0 : r0 ≤ v := hv _ (List.mem_cons_self ..)
    have ih := getD_specFold r0 P c specs (setCol Rs (v - r0) (P.getD p 0) y)
      (fun sp hsp => hv sp (List.mem_cons_of_mem _ hsp)) hnd
    simp only [specFold, List.foldl_cons] at ih ⊢
    rw [ih, List.find?_cons]
    by_cases hc : v = r0 + c
    · subst hc
      have hn : specs.find? (·.1 == r0 + c) = none := by
        rw [List.find?_eq_none]
        intro sp hsp he
        simp only [beq_iff_eq] at he
        exact hx (he ▸ List.mem_map.mpr ⟨sp, hsp, rfl⟩)
      simp only [hn, beq_self_eq_true, getD_setCol]
      simp
    · have hc' : (v == r0 + c) = false := by simpa using hc
      simp only [hc']
      have hne : c ≠ v - r0 := by omega
      rcases h : specs.find? (·.1 == r0 + c) with _ | ⟨_, p', y'⟩ <;>
        simp only [h, getD_setCol, hne, ↓reduceIte]

theorem nodup_runAssignsK (r0 L n k : Nat) :
    ((runAssignsK r0 L n k).map (·.1)).Nodup' = true := by
  have hr : ∀ m, ((List.range m).map fun s => r0 + s).Nodup' = true ∧
      ∀ s ∈ (List.range m).map (fun s => r0 + s), s < r0 + m := by
    intro m
    induction m with
    | zero => simp [List.Nodup']
    | succ m ih =>
      rw [List.range_succ, List.map_append]
      refine ⟨?_, ?_⟩
      · -- nodup of l ++ [x] with x larger than every element of l
        have key : ∀ (l : List Nat) (x : Nat), l.Nodup' = true → (∀ y ∈ l, y < x) →
            (l ++ [x]).Nodup' = true := by
          intro l x
          induction l with
          | nil => intro _ _; simp [List.Nodup']
          | cons y l ihl =>
            intro hl hlt
            simp only [List.Nodup', Bool.and_eq_true, Bool.not_eq_true', List.contains_eq_mem,
              decide_eq_false_iff_not, List.cons_append] at hl ⊢
            refine ⟨?_, ihl hl.2 fun z hz => hlt z (List.mem_cons_of_mem _ hz)⟩
            simp only [List.mem_append, List.mem_singleton, not_or]
            exact ⟨hl.1, by have := hlt y (List.mem_cons_self ..); omega⟩
        exact key _ _ ih.1 ih.2
      · intro s hs
        simp only [List.mem_append, List.mem_map, List.mem_singleton] at hs
        rcases hs with hs | ⟨_, rfl, rfl⟩
        · have := ih.2 s (List.mem_map.mpr hs); omega
        · omega
  simp only [runAssignsK, List.map_append, List.map_map]
  split
  · rename_i hn
    simp only [List.map_cons, List.map_nil, List.singleton_append, List.Nodup', Bool.and_eq_true,
      Bool.not_eq_true', List.contains_eq_mem, decide_eq_false_iff_not]
    refine ⟨fun h => ?_, by simpa [Function.comp_def] using (hr n).1⟩
    have := (hr n).2 (r0 + n) (by simpa [Function.comp_def] using h)
    omega
  · simpa [Function.comp_def] using (hr n).1

theorem find_runAssignsK (r0 L n k c : Nat) :
    (runAssignsK r0 L n k).find? (·.1 == r0 + c) =
      if c = n ∧ n + 1 < k then some (r0 + n, 0, n + 1)
      else if c < n then some (r0 + c, L + c, nextMark n k) else none := by
  have hr : ∀ m, ((List.range m).map fun s => (r0 + s, L + s, nextMark n k)).find?
      (·.1 == r0 + c) = if c < m then some (r0 + c, L + c, nextMark n k) else none := by
    intro m
    induction m with
    | zero => simp
    | succ m ih =>
      rw [List.range_succ, List.map_append, List.find?_append, ih]
      by_cases hc : c < m
      · simp [hc, show c < m + 1 by omega]
      · by_cases hcm : c = m
        · subst hcm; simp
        · simp [hc, hcm, show ¬ c < m + 1 by omega, Ne.symm hcm]
  simp only [runAssignsK, List.find?_append, hr]
  by_cases hn : n + 1 < k
  · by_cases hc : c = n
    · subst hc; simp [hn]
    · simp [hn, hc, Ne.symm hc]
  · simp [hn]

section Cols

variable {M : Model} {T : TS} {β : Bounds}

theorem SCtx.ent_inj (c : SCtx M T β) {i j : Nat} {x y : Act} (hi : c.sp.steps[i]? = some x)
    (hj : c.sp.steps[j]? = some y) (h : x.ent = y.ent) : i = j := by
  obtain ⟨hil, rfl⟩ := List.getElem?_eq_some_iff.mp hi
  obtain ⟨hjl, rfl⟩ := List.getElem?_eq_some_iff.mp hj
  exact nodup'_inj c.hnd (by simpa using hil) (by simpa using hjl) (by simpa using h)

theorem SCtx.mem_take_ents (c : SCtx M T β) {n : Nat} {e : Nat} :
    e ∈ (c.sp.steps.take n).map (·.ent) ↔ ∃ s a, s < n ∧ c.sp.steps[s]? = some a ∧ a.ent = e := by
  constructor
  · intro h
    obtain ⟨a, ha, rfl⟩ := List.mem_map.mp h
    obtain ⟨s, hs⟩ := List.mem_iff_getElem?.mp ha
    rw [List.getElem?_take] at hs
    split at hs
    · exact ⟨s, a, by assumption, hs, rfl⟩
    · cases hs
  · rintro ⟨s, a, hs, ha, rfl⟩
    have hs' : (c.sp.steps.take n)[s]? = some a := by
      rw [List.getElem?_take, if_pos hs]
      exact ha
    exact List.mem_map.mpr ⟨a, List.mem_iff_getElem?.mpr ⟨s, hs'⟩, rfl⟩

theorem SCtx.length_runEnts (c : SCtx M T β) : c.runEnts.length = c.k - 1 := by
  simp [SCtx.runEnts, SCtx.k]

theorem SCtx.runEnts_get (c : SCtx M T β) {i : Nat} (hi : i < c.k - 1) :
    ∃ a, c.sp.steps[i]? = some a ∧ c.runEnts[i]? = some a.ent := by
  have hil : i < c.sp.steps.length := by simp only [SCtx.k] at hi; omega
  refine ⟨c.sp.steps[i], List.getElem?_eq_getElem hil, ?_⟩
  simp only [SCtx.runEnts, List.getElem?_map, List.getElem?_take]
  rw [if_pos hi, List.getElem?_eq_getElem hil]
  rfl

theorem ext_getD {l1 l2 : List (List Nat)} (hl : l1.length = l2.length)
    (h : ∀ i < l1.length, l1.getD i [] = l2.getD i []) : l1 = l2 := by
  apply List.ext_getElem hl
  intro i h1 h2
  have := h i h1
  simpa [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h1, List.getElem?_eq_getElem h2]
    using this

/-- The run columns after step `n`: its own row's mark, if its entity has a run var, and each
earlier row's, set as its run assignments say. -/
theorem SCtx.cols_step (c : SCtx M T β) {s : State} (hR : RunInvK c.runEnts s) {n : Nat}
    {a : Act} (hna : c.sp.steps[n]? = some a) {i : Nat} {r : Row} (hr01 : Runs01 r)
    {bd js : List Nat} (hbd0 : bd.getD 0 0 = i) {L : Nat} (hbd : bd.length = L) (hL : 0 < L)
    (hjs : js.length = n) :
    c.cols (markRows (nextMark n c.k) (((c.sp.steps.take n).map (·.ent)).zip js)
        (s.put a.ent i (r.setRun 0 (nextMark n c.k)))) =
      specFold c.r0 (bd ++ js) (runAssignsK c.r0 L n c.k) (c.cols s) := by
  have hnk : n < c.k := (List.getElem?_eq_some_iff.mp hna).1
  have hlen_earl : ((c.sp.steps.take n).map (·.ent)).length = n := by
    simp [List.length_take]; simp only [SCtx.k] at hnk; omega
  have hnd_earl : ((((c.sp.steps.take n).map (·.ent)).zip js).map (·.1)).Nodup' = true := by
    rw [List.map_fst_zip (by omega)]
    rw [List.map_take]
    exact nodup'_take _ n c.hnd
  apply ext_getD
  · rw [length_specFold]; simp [SCtx.cols]
  intro c' hc'
  have hc'k : c' < c.k - 1 := by simpa [SCtx.cols, c.length_runEnts] using hc'
  obtain ⟨a', ha', hre⟩ := c.runEnts_get hc'k
  have hcolget : ∀ t, (c.cols t).getD c' [] = runCol a'.ent t := by
    intro t
    simp [SCtx.cols, List.getD_eq_getElem?_getD, List.getElem?_map, hre]
  rw [hcolget, getD_specFold c.r0 (bd ++ js) c' _ _ (fun _ h => runAssignsK_le h)
    (nodup_runAssignsK _ _ _ _), find_runAssignsK, hcolget]
  by_cases hcn : c' = n
  · subst hcn
    have heq : a' = a := Option.some.inj (ha'.symm.trans hna)
    subst heq
    have hnk1 : c' + 1 < c.k := by omega
    simp only [hnk1, and_self, ↓reduceIte]
    have hnot : a'.ent ∉ (((c.sp.steps.take c').map (·.ent)).zip js).map (·.1) := by
      rw [List.map_fst_zip (by omega), c.mem_take_ents]
      rintro ⟨s', a'', hs', hs'', he⟩
      have := c.ent_inj hs'' hna he
      omega
    rw [runCol_markRows_ne _ _ _ hnot, runCol_put, setRun_runK hr01, getD_append_lt' (by omega),
      hbd0]
    simp [nextMark, hnk1]
  · by_cases hlt : c' < n
    · simp only [hcn, false_and, ↓reduceIte, hlt]
      have hjc : c' < js.length := by omega
      have hmem : (a'.ent, js[c']) ∈ ((c.sp.steps.take n).map (·.ent)).zip js := by
        rw [List.mem_iff_getElem]
        refine ⟨c', by rw [List.length_zip, hlen_earl]; omega, ?_⟩
        obtain ⟨_, hga⟩ := List.getElem?_eq_some_iff.mp ha'
        simp [List.getElem_zip, List.getElem_map, List.getElem_take, hga]
      have hne : a.ent ≠ a'.ent := fun he => hcn (c.ent_inj ha' hna he.symm)
      rw [runCol_markRows _ _ _ hnd_earl hmem, runCol_put_ne hne,
        State.row_put_other _ _ _ _ _ _ (Or.inl (Ne.symm hne)), setRun_runK (hR.runs _ _)]
      have hp : (bd ++ js).getD (L + c') 0 = js[c'] := by
        simp [List.getD_eq_getElem?_getD, List.getElem?_append_right, hbd, hjc]
      rw [hp]
    · simp only [hcn, false_and, ↓reduceIte, hlt]
      have hnot : a'.ent ∉ (((c.sp.steps.take n).map (·.ent)).zip js).map (·.1) := by
        rw [List.map_fst_zip (by omega), c.mem_take_ents]
        rintro ⟨s', a'', hs', hs'', he⟩
        have := c.ent_inj hs'' ha' he
        omega
      have hne : a.ent ≠ a'.ent := fun he => hcn (c.ent_inj ha' hna he.symm)
      rw [runCol_markRows_ne _ _ _ hnot, runCol_put_ne hne]

end Cols

/-! ## The built step of a split step -/

section StepN

variable {M : Model} {T : TS} {β : Bounds}

/-- The built action of a `Core₁` action has its row's param first. -/
theorem params_head {M : Model} {T : TS} {m : Nat} {a : Act} {b : Built.Action}
    (hab : actOk1 M T m a b = true) : ∃ p0 P, b.params = p0 :: P := by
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
  obtain ⟨-, hrow⟩ := hab'
  have hloc : Built.Action.local T bi a.kind (strip T b) = true := by
    unfold actOk at hrow
    simp only [he, hbi, hen, Bool.and_eq_true] at hrow
    exact hrow.1
  have := (rowLocal_of_local hloc).params
  cases hbp : b.params with
  | nil => simp [strip, hbp] at this
  | cons p0 P => exact ⟨p0, P, rfl⟩

theorem bindings_append (T : TS) (S : Built.State) (P : List Param) :
    ∀ (Q : List Param), T.bindings S (P ++ Q) =
      (T.bindings S P).flatMap fun bd => (T.bindings S Q).map (bd ++ ·) := by
  induction P with
  | nil => intro Q; simp [TS.bindings]
  | cons q P ih =>
    intro Q
    simp only [List.cons_append, TS.bindings, List.foldr_cons] at ih ⊢
    rw [ih]
    simp only [List.flatMap_assoc, List.map_flatMap, List.flatMap_map, List.map_map]
    rfl

theorem mem_bindings_range (T : TS) (S : Built.State) (g : Nat → Param) (len : Nat → Nat)
    (hc : ∀ s, T.candidates S (g s) = List.range (len s)) :
    ∀ (n : Nat) (js : List Nat), js ∈ T.bindings S ((List.range n).map g) ↔
      js.length = n ∧ ∀ s (h : s < js.length), js[s] < len s
  | 0, js => by simp [TS.bindings]; intro h; subst h; simp
  | n + 1, js => by
    rw [List.range_succ, List.map_append, List.map_singleton, bindings_append_one, hc,
      List.mem_flatMap]
    simp only [List.mem_map, List.mem_range]
    constructor
    · rintro ⟨bd, hbd, j, hj, rfl⟩
      obtain ⟨hl, hall⟩ := (mem_bindings_range T S g len hc n bd).mp hbd
      refine ⟨by simp [hl], fun s hs => ?_⟩
      by_cases hsn : s < bd.length
      · rw [List.getElem_append_left hsn]; exact hall s hsn
      · have : s = bd.length := by simp at hs; omega
        subst this
        simp [hl, hj]
    · rintro ⟨hl, hall⟩
      refine ⟨js.take n, (mem_bindings_range T S g len hc n _).mpr ⟨by simp; omega, fun s hs => ?_⟩,
        js[n]'(by omega), ?_, ?_⟩
      · simp only [List.getElem_take]
        exact hall s (by simp at hs; omega)
      · exact hall n (by omega)
      · conv => rhs; rw [← List.take_append_drop n js]
        congr 1
        rw [List.drop_eq_getElem_cons (by omega), List.drop_eq_nil_of_le (by omega)]

theorem forall_zip_iff {xs js : List Nat} (hl : xs.length = js.length) {Q : Nat → Nat → Prop} :
    (∀ p ∈ xs.zip js, Q p.1 p.2) ↔ ∀ s (h1 : s < xs.length) (h2 : s < js.length), Q xs[s] js[s] := by
  constructor
  · intro h s h1 h2
    exact h (xs[s], js[s]) (List.mem_iff_getElem.mpr ⟨s, by simp; omega, by simp⟩)
  · intro h p hp
    obtain ⟨s, hs, rfl⟩ := List.mem_iff_getElem.mp hp
    simp only [List.length_zip] at hs
    simp only [List.getElem_zip]
    exact h s (by omega) (by omega)

theorem enc1_markRows {M : Model} {T : TS} (v : Nat) (bound : List (Nat × Nat)) (t : State)
    (h : ∀ p ∈ bound, p.2 < (t.rows p.1).length) : enc1 M T (markRows v bound t) = enc1 M T t := by
  rw [← enc1_erase, markRows_erase v bound t h, enc1_erase]

/-- The run guards of step `n`, read on the run columns. -/
theorem SCtx.runGuards_iff (c : SCtx M T β) {s : State} {n : Nat} {a : Act}
    (hna : c.sp.steps[n]? = some a) {bd js : List Nat} {L : Nat} (hbd : bd.length = L)
    (hL : 0 < L) (hjs : js.length = n) :
    ((runGuardsK c.r0 L n c.k a.kind).all fun (v, p, x) =>
        ((c.cols s).getD (v - c.r0) []).getD ((bd ++ js).getD p 0) 0 == x) = true ↔
      (n + 1 < c.k ∧ a.kind ≠ .create → (s.row a.ent (bd.getD 0 0)).run 0 = 0) ∧
      ∀ s' (h : s' < js.length) a', c.sp.steps[s']? = some a' → (s.row a'.ent js[s']).run 0 = n := by
  have hnk : n < c.k := (List.getElem?_eq_some_iff.mp hna).1
  have hcol : ∀ i a', c.sp.steps[i]? = some a' → i < c.k - 1 → ∀ j,
      ((c.cols s).getD i []).getD j 0 = (s.row a'.ent j).run 0 := by
    intro i a' ha' hi j
    obtain ⟨a'', ha'', hre⟩ := c.runEnts_get hi
    rw [ha'] at ha''; cases ha''
    simp [SCtx.cols, List.getD_eq_getElem?_getD, List.getElem?_map, hre, ← getD_runCol]
  simp only [runGuardsK, List.all_append, Bool.and_eq_true, List.all_map, List.all_eq_true,
    List.mem_range, Function.comp_apply, beq_iff_eq]
  constructor
  · rintro ⟨hown, hearl⟩
    refine ⟨fun ⟨h1, h2⟩ => ?_, fun s' hs' a' ha' => ?_⟩
    · have := hown (c.r0 + n, 0, 0) (by simp [h1, h2])
      simp only [Nat.add_sub_cancel_left] at this
      rw [hcol n a hna (by omega), getD_append_lt' (by omega)] at this
      exact this
    · have := hearl s' (by omega)
      simp only [Nat.add_sub_cancel_left] at this
      rw [hcol s' a' ha' (by omega)] at this
      simpa [List.getD_eq_getElem?_getD, List.getElem?_append_right, hbd, hs'] using this
  · rintro ⟨hown, hearl⟩
    refine ⟨fun x hx => ?_, fun s' hs' => ?_⟩
    · split at hx
      · rename_i hc
        simp only [Bool.and_eq_true, decide_eq_true_eq, bne_iff_ne, ne_eq] at hc
        simp only [List.mem_singleton] at hx
        subst hx
        simp only [Nat.add_sub_cancel_left]
        rw [hcol n a hna (by omega), getD_append_lt' (by omega)]
        exact hown hc
      · simp at hx
    · simp only [Nat.add_sub_cancel_left]
      obtain ⟨a', ha'⟩ : ∃ a', c.sp.steps[s']? = some a' :=
        ⟨_, List.getElem?_eq_getElem (by simp only [SCtx.k] at hnk; omega)⟩
      rw [hcol s' a' ha' (by omega)]
      have := hearl s' (by omega) a' ha'
      simpa [List.getD_eq_getElem?_getD, List.getElem?_append_right, hbd, show s' < js.length by omega]
        using this

/-- The built action of step `n` steps as step `n`. -/
theorem SCtx.step_n (c : SCtx M T β) {s : State} (hI : c.Inv s) {n : Nat} {a : Act}
    (hna : c.sp.steps[n]? = some a) {b : Action} (hf : T.acts.find? (·.name == a.name) = some b)
    (t : Built.State) :
    t ∈ stepOf T b (c.enc s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.splitSucc β.intMax s 0 n c.sp a) ∧ t = c.enc t0 := by
  have hnk : n < c.k := (List.getElem?_eq_some_iff.mp hna).1
  obtain ⟨b', hf', hokb⟩ := c.act hna
  rw [hf] at hf'; cases hf'
  have hok := StepOk.of hokb
  have ha := c.mem_step hna
  obtain ⟨b'', hf'', hab⟩ := c.ok ha
  rw [hf] at hf''; cases hf''
  have hcp := c.copies ha
  have hP := hok.params
  have hparams : b.params = b.params.take (b.params.length - n) ++ earlierParams M T c.sp n := by
    rw [← hok.hdrop, List.take_append_drop]
  have hLlen : (b.params.take (b.params.length - n)).length = b.params.length - n := by
    simp only [List.length_take]; omega
  obtain ⟨p0, P', hp0⟩ := params_head hab
  have hL : 0 < b.params.length - n := by
    rw [← hLlen, ← hP, hp0]; simp
  -- The earlier params bind the slots of the earlier steps' entities.
  let len : Nat → Nat := fun s' => (((TSk T c.r0).ent? (((c.sp.steps[s']?).bind fun a =>
    bent M T a.ent).getD 0)).map (·.slots)).getD 0
  have hcE : ∀ s', (TSk T c.r0).candidates (enc1 (MS M) (TSk T c.r0) s)
      ⟨((c.sp.steps[s']?).bind fun a => bent M T a.ent).getD 0, .earlier (s' + 1)⟩ =
      List.range (len s') := by
    intro s'
    unfold TS.candidates
    simp only [len]
    cases (TSk T c.r0).ent? (((c.sp.steps[s']?).bind fun a => bent M T a.ent).getD 0) with
    | none => rfl
    | some en => rfl
  have hlenE : ∀ s' a', s' < n → c.sp.steps[s']? = some a' → len s' = (s.rows a'.ent).length := by
    intro s' a' hs' ha'
    obtain ⟨-, bA, -, hbA, -⟩ := c.var ha' (by omega)
    obtain ⟨en, hen⟩ := ent_of_bent hbA
    obtain ⟨_, -, hab'⟩ := c.ok (c.mem_step ha')
    obtain ⟨e', he'⟩ := ent_of_actOk1 hab'
    have hm := ment_of_bent c.checked.mnames hbA
    have := (hI.1 bA en a'.ent e' hen hm he').2.1
    rw [length_rows_erase] at this
    simp only [len, ha', Option.bind_some, hbA, Option.getD_some, ent?_TSk, hen, Option.map_some]
    exact this.symm
  have hmemE := mem_bindings_range (TSk T c.r0) (enc1 (MS M) (TSk T c.r0) s) _ len hcE n
  have hlen_earl : ((c.sp.steps.take n).map (·.ent)).length = n := by
    simp only [List.length_map, List.length_take]; simp only [SCtx.k] at hnk; omega
  have hearl_get : ∀ s' (h : s' < ((c.sp.steps.take n).map (·.ent)).length),
      ∃ a', c.sp.steps[s']? = some a' ∧ ((c.sp.steps.take n).map (·.ent))[s'] = a'.ent := by
    intro s' h
    have hs' : s' < c.sp.steps.length := by simp only [SCtx.k] at hnk; omega
    exact ⟨c.sp.steps[s'], List.getElem?_eq_getElem hs', by simp⟩
  have hsplit := fun t0 => mem_splitN (M := M) (m := β.intMax) (s := s) (t := t0) (sp := c.sp)
    (n := n) c.hnd (c.guards ha) hcp
  -- The own row's mark, at the last step.
  have hlast : ¬ n + 1 < c.k → ∀ j, (s.row a.ent j).run 0 = 0 := by
    intro hn j
    have hnot : a.ent ∉ c.runEnts := by
      rw [SCtx.runEnts, c.mem_take_ents]
      rintro ⟨s', a', hs', ha', he⟩
      have := c.ent_inj ha' hna he
      omega
    simp [Row.run, hI.2.ne hnot]
  have henc : ∀ {k e os r} {js bd : List Nat}, k ∈ a.slots s →
      r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k) →
      js.length = n → bd.getD 0 0 = k → bd.length = b.params.length - n →
      (∀ s' (h1 : s' < ((c.sp.steps.take n).map (·.ent)).length) (h2 : s' < js.length),
        js[s'] < (s.rows ((c.sp.steps.take n).map (·.ent))[s']).length) →
      c.enc (markRows (nextMark n c.k) (((c.sp.steps.take n).map (·.ent)).zip js)
          (s.put a.ent k (r.setRun 0 (nextMark n c.k)))) =
        enc1 (MS M) (TSk T c.r0) (s.put a.ent k r) ++
          specFold c.r0 (bd ++ js) (runAssignsK c.r0 (b.params.length - n) n c.k) (c.cols s) := by
    intro k e os r js bd hk hr hjl hbd0 hbdl hrng
    unfold SCtx.enc
    rw [enc1_markRows, enc1_put_setRun,
      c.cols_step hI.2 hna (runs01_post hI.2 hk hcp hr) hbd0 hbdl hL hjl]
    intro p hp
    rw [State.length_rows_put]
    exact (forall_zip_iff (xs := (c.sp.steps.take n).map (·.ent)) (js := js)
      (Q := fun x j => j < (s.rows x).length) (by rw [hlen_earl, hjl])).mpr hrng p hp
  unfold stepOf
  conv => lhs; rw [SCtx.enc]
  rw [bindings_appK c.run (c.length_enc1 s), hparams, bindings_append]
  simp only [List.mem_flatMap, List.mem_map]
  constructor
  · rintro ⟨_, ⟨bd, hbd, js, hjs, rfl⟩, ht⟩
    have hbdl : bd.length = b.params.length - n := (length_mem_bindings hbd).trans hLlen
    obtain ⟨hjl, hjr⟩ := (hmemE js).mp (by simpa [earlierParams] using hjs)
    obtain ⟨hg, t0, ht0, rfl⟩ :=
      (stepN_bind c hna hok (c.length_enc1 s) (c.cols s) hbdl t).mp ht
    obtain ⟨e, he, hk, hd, os, hos, r, hr, rfl⟩ :=
      (act_at_erase c.checked.base hI.1 ha hab (bd.getD 0 0) t0).mp
        ⟨bd, by rw [hP]; exact hbd, rfl, ht0⟩
    obtain ⟨hown, hearl⟩ := (c.runGuards_iff hna hbdl hL hjl).mp hg
    have hrng : ∀ s' (h1 : s' < ((c.sp.steps.take n).map (·.ent)).length) (h2 : s' < js.length),
        js[s'] < (s.rows ((c.sp.steps.take n).map (·.ent))[s']).length := by
      intro s' h1 h2
      obtain ⟨a', ha', he'⟩ := hearl_get s' h1
      rw [he', ← hlenE s' a' (by omega) ha']
      exact hjr s' h2
    refine ⟨_, (hsplit _).mpr ⟨e, he, _, hk, ?_, hd, os, hos, r, hr, js, by rw [hlen_earl, hjl],
      (forall_zip_iff (xs := (c.sp.steps.take n).map (·.ent)) (js := js)
        (Q := fun x j => j < (s.rows x).length ∧ (s.row x j).run 0 = n)
        (by rw [hlen_earl, hjl])).mpr fun s' h1 h2 => ⟨hrng s' h1 h2, ?_⟩, rfl⟩,
      (henc hk hr hjl rfl hbdl hrng).symm⟩
    · by_cases hcr : a.kind = .create
      · exact Or.inl hcr
      · by_cases hnk1 : n + 1 < c.k
        · exact Or.inr (hown ⟨hnk1, hcr⟩)
        · exact Or.inr (hlast hnk1 _)
    · obtain ⟨a', ha', he'⟩ := hearl_get s' h1
      rw [he']
      exact hearl s' h2 a' ha'
  · rintro ⟨t0, hl, rfl⟩
    obtain ⟨e, he, k, hk, hr0, hd, os, hos, r, hr, js, hjl, hall, rfl⟩ := (hsplit t0).mp hl
    rw [hlen_earl] at hjl
    have hall' := (forall_zip_iff (xs := (c.sp.steps.take n).map (·.ent)) (js := js)
      (Q := fun x j => j < (s.rows x).length ∧ (s.row x j).run 0 = n)
      (by rw [hlen_earl, hjl])).mp hall
    obtain ⟨bd, hbd, hbd0, ht0⟩ := (act_at_erase c.checked.base hI.1 ha hab k _).mpr
      ⟨e, he, hk, hd, os, hos, r, hr, rfl⟩
    rw [hP] at hbd
    have hbdl : bd.length = b.params.length - n := (length_mem_bindings hbd).trans hLlen
    have hrng : ∀ s' (h1 : s' < ((c.sp.steps.take n).map (·.ent)).length) (h2 : s' < js.length),
        js[s'] < (s.rows ((c.sp.steps.take n).map (·.ent))[s']).length :=
      fun s' h1 h2 => (hall' s' h1 h2).1
    have hjs : js ∈ (TSk T c.r0).bindings (enc1 (MS M) (TSk T c.r0) s) (earlierParams M T c.sp n) := by
      have := (hmemE js).mpr ⟨hjl, fun s' h2 => by
        obtain ⟨a', ha', he'⟩ := hearl_get s' (by omega)
        rw [hlenE s' a' (by omega) ha', ← he']
        exact hrng s' (by omega) h2⟩
      simpa [earlierParams] using this
    refine ⟨_, ⟨bd, hbd, js, hjs, rfl⟩, (stepN_bind c hna hok (c.length_enc1 s) (c.cols s) hbdl _).mpr
      ⟨(c.runGuards_iff hna hbdl hL hjl).mpr ⟨fun ⟨_, hcr⟩ => ?_, fun s' h2 a' ha' => ?_⟩, _, ht0,
        henc hk hr hjl hbd0 hbdl hrng⟩⟩
    · rw [hbd0]
      rcases hr0 with h | h
      · exact absurd h hcr
      · exact h
    · have := (hall' s' (by omega) h2).2
      obtain ⟨a'', ha'', he''⟩ := hearl_get s' (by omega)
      rw [ha'] at ha''; cases ha''
      rw [he''] at this
      exact this

end StepN

/-! ## The invariant, step and start -/

section Inv

variable {M : Model} {T : TS} {β : Bounds}

/-- Lemma I1 of a split use case, the step: `SCtx.Inv` holds of every successor of a state
satisfying it. -/
theorem SCtx.inv_succ (c : SCtx M T β) {s : State} (hI : c.Inv s) {l : Label} {t : State}
    (hl : (l, t) ∈ M.succ β.intMax s) : c.Inv t := by
  rcases c.mem_succ.mp hl with h | ⟨n, a, hna, h⟩
  · obtain ⟨a, hj, e, he, k, hk, hd, os, hos, r, hr, rfl⟩ :=
      (c.succActs_iff l.act).mp ⟨l, h, rfl⟩
    have hjl : l.act < M.acts.length := (List.getElem?_eq_some_iff.mp hj).1
    have ha := c.acts_mem (List.mem_of_getElem? hj)
    exact ⟨c.inv_erase hI.1 (by rw [MS_acts_lt hjl]; exact hj) he hk hd hos hr,
      hI.2.post hk (c.copies ha) hr⟩
  · have hnk : n < c.k := (List.getElem?_eq_some_iff.mp hna).1
    have ha := c.mem_step hna
    obtain ⟨e, he, i, hi, -, hd, os, hos, r, hr, js, hjl, hall, rfl⟩ :=
      (mem_splitN c.hnd (c.guards ha) (c.copies ha)).mp ⟨l, h⟩
    rw [show c.sp.steps.length = c.k from rfl]
    have h01 := runs01_post hI.2 hi (c.copies ha) hr
    have hlen_earl : ((c.sp.steps.take n).map (·.ent)).length = n := by
      simp only [List.length_map, List.length_take]; simp only [SCtx.k] at hnk; omega
    have hrng : ∀ p ∈ ((c.sp.steps.take n).map (·.ent)).zip js,
        p.2 < ((s.put a.ent i (r.setRun 0 (nextMark n c.k))).rows p.1).length := by
      intro p hp
      rw [State.length_rows_put]
      exact (hall p hp).1
    have hnd_b : ((((c.sp.steps.take n).map (·.ent)).zip js).map (·.1)).Nodup' = true := by
      rw [List.map_fst_zip (by omega), List.map_take]
      exact nodup'_take _ n c.hnd
    refine ⟨?_, ?_⟩
    · rw [markRows_erase _ _ _ hrng, put_erase, eraseRow_setRun, ← put_erase]
      exact c.inv_erase hI.1 (by rw [c.idx]; exact hna) he hi hd hos hr
    · have hR1 : RunInvK c.runEnts (s.put a.ent i (r.setRun 0 (nextMark n c.k))) := by
        apply hI.2.put
        · intro hab
          exact absurd (show r.ex = .absent from hab) (post_ne_absent hi hr)
        · rw [setRun_runsK h01]
          split
          · exact Or.inl rfl
          · rename_i hv
            refine Or.inr ⟨?_, _, hv, rfl⟩
            have hn1 : n + 1 < c.k := by
              by_cases hc : n + 1 < c.k
              · exact hc
              · exact absurd (by simp [nextMark, hc]) hv
            rw [SCtx.runEnts, c.mem_take_ents]
            exact ⟨n, a, by omega, hna, rfl⟩
      apply RunInvK.markRows _ _ hR1 hnd_b
      intro p hp
      have hp' := hall p hp
      obtain ⟨s', hs', he'⟩ := List.mem_iff_getElem.mp hp
      simp only [List.length_zip] at hs'
      have hs1 : s' < n := by omega
      subst he'
      have hs'l : s' < c.sp.steps.length := by simp only [SCtx.k] at hnk; omega
      have hne : a.ent ≠ c.sp.steps[s'].ent := by
        intro heq
        have := c.ent_inj hna (List.getElem?_eq_getElem hs'l) heq
        omega
      simp only [List.getElem_zip, List.getElem_map, List.getElem_take] at hp' ⊢
      refine ⟨?_, ?_⟩
      · rw [SCtx.runEnts, c.mem_take_ents]
        exact ⟨s', c.sp.steps[s'], by omega, List.getElem?_eq_getElem hs'l, rfl⟩
      · rw [State.row_put_other _ _ _ _ _ _ (Or.inl (Ne.symm hne)), hp'.2]
        omega

theorem cartesian_append_singles {α : Type} :
    ∀ (cs : List α) (L : List (List α)),
      cartesian (L ++ cs.map fun c => [c]) = (cartesian L).map (· ++ cs)
  | [], L => by simp
  | c :: cs, L => by
    rw [List.map_cons, show L ++ [c] :: cs.map (fun c => [c]) = (L ++ [[c]]) ++ cs.map (fun c => [c])
      by simp, cartesian_append_singles cs, cartesian_append_single, List.map_map]
    congr 1
    funext l
    simp

/-- The slots of the entity of step `i`. -/
def SCtx.slotsAt (c : SCtx M T β) (i : Nat) : Nat :=
  ((((c.sp.steps[i]?).bind fun a => bent M T a.ent).bind T.ent?).map (·.slots)).getD 0

theorem SCtx.perVar_TSk (c : SCtx M T β) {v : Nat} (hv : v < c.r0) (y : Var) :
    perVar1 (TSk T c.r0) v y = perVar1 T v y := by
  have hsv : (TSk T c.r0).startVals v = T.startVals v := by
    funext k
    simp only [TS.startVals, c.run.var? hv]
    rfl
  simp only [perVar1, ent?_TSk, hsv]

theorem SCtx.perVar_run (c : SCtx M T β) {i : Nat} (hi : i < c.k - 1) {x : Var}
    (hx : T.var? (c.r0 + i) = some x) :
    perVar1 T (c.r0 + i) x = [List.replicate (c.slotsAt i) 0] := by
  obtain ⟨a, ha, -⟩ := c.runEnts_get hi
  obtain ⟨x', bA, hx', hbA, hxk, hxb, hxs, -⟩ := c.var ha (by omega)
  rw [hx] at hx'; cases hx'
  obtain ⟨en, hen⟩ := ent_of_bent hbA
  have hsl : c.slotsAt i = en.slots := by simp [SCtx.slotsAt, ha, hbA, hen]
  have hsv : (fun k => T.startVals (c.r0 + i) k) = fun _ => [0] := by
    funext k; simp [TS.startVals, hx, hxs, hxb]
  have hne : (c.r0 + i == en.exists) = false := by
    simp only [beq_eq_false_iff_ne]
    have := (c.run.ents _ _ hen).1
    omega
  simp only [perVar1, hxk, Option.bind_some, hen, hne, Bool.false_eq_true, ↓reduceIte, hsl]
  split
  · rw [show (List.range en.slots).map (T.startVals (c.r0 + i)) =
        (List.range en.slots).map fun _ => [0] from by rw [← hsv],
      cartesian_single (fun _ => [0]) (fun _ => 0) _ (fun _ _ => rfl)]
    simp [List.map_const']
  · rw [hxb]

/-- The built initial states: those without the run vars, with the run columns at none. -/
theorem SCtx.inits (c : SCtx M T β) :
    T.inits = (TSk T c.r0).inits.map
      (· ++ (List.range (c.k - 1)).map fun i => List.replicate (c.slotsAt i) 0) := by
  have hle := c.run.le
  have hlen : (TSk T c.r0).vars.length = c.r0 := by simp [TSk]; omega
  have hdl : (T.vars.drop c.r0).length = c.k - 1 := by
    simp only [List.length_drop, SCtx.r0, SCtx.k]; have := c.hle; omega
  have hvars : T.vars = (TSk T c.r0).vars ++ T.vars.drop c.r0 := by
    simp only [TSk]; rw [List.take_append_drop]
  rw [inits_cart, inits_cart, ← cartesian_append_singles]
  congr 1
  conv => lhs; rw [hvars]
  rw [List.zipIdx_append, List.map_append, hlen]
  congr 1
  · apply List.map_congr_left
    rintro ⟨y, v⟩ hyv
    have hv : v < c.r0 := by
      have := (List.mem_zipIdx hyv).2.1
      rw [hlen] at this
      omega
    exact (c.perVar_TSk hv y).symm
  · apply List.ext_getElem (by simp [hdl])
    intro i h1 h2
    have hi : i < c.k - 1 := by simpa [hdl] using h1
    simp only [List.getElem_map, List.getElem_zipIdx, List.getElem_range, Nat.zero_add]
    have hx : T.var? (c.r0 + i) = some (T.vars.drop c.r0)[i] := by
      simp only [TS.var?, List.getElem_drop]
      exact List.getElem?_eq_getElem _
    exact c.perVar_run hi hx

end Inv

/-! ## The theorem for split use cases of any number of steps -/

section Thm

variable {M : Model} {T : TS} {β : Bounds}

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

theorem SCtx.idx_inj (c : SCtx M T β) {i j : Nat} {x y : Act} (hi : (MS M).acts[i]? = some x)
    (hj : (MS M).acts[j]? = some y) (h : x.name = y.name) : i = j := by
  obtain ⟨hil, rfl⟩ := List.getElem?_eq_some_iff.mp hi
  obtain ⟨hjl, rfl⟩ := List.getElem?_eq_some_iff.mp hj
  exact nodup'_inj c.hnames (by simpa using hil) (by simpa using hjl) (by simpa using h)

theorem SCtx.name_acts_ne (c : SCtx M T β) {j : Nat} {a : Act} (hj : M.acts[j]? = some a)
    {i : Nat} {a' : Act} (hi : c.sp.steps[i]? = some a') : a.name ≠ a'.name := by
  have hjl : j < M.acts.length := (List.getElem?_eq_some_iff.mp hj).1
  have hj' : (MS M).acts[j]? = some a := by rw [MS_acts_lt hjl]; exact hj
  intro h
  have := c.idx_inj hj' (by rw [c.idx]; exact hi) h
  omega

theorem SCtx.name_steps_inj (c : SCtx M T β) {i j : Nat} {a a' : Act}
    (hi : c.sp.steps[i]? = some a) (hj : c.sp.steps[j]? = some a') (h : a.name = a'.name) :
    i = j := by
  have := c.idx_inj (by rw [c.idx]; exact hi) (by rw [c.idx]; exact hj) h
  omega

/-- The model's steps by the name of their action. -/
theorem SCtx.named_iff (c : SCtx M T β) {m : Nat} {s t0 : State} {n : String} :
    (∃ l, (l, t0) ∈ M.succ m s ∧ M.stepName l = some n) ↔
      (∃ l, (l, t0) ∈ M.succActs m s ∧ (M.acts[l.act]?).map (·.name) = some n) ∨
      ∃ i a, c.sp.steps[i]? = some a ∧ a.name = n ∧ ∃ l, (l, t0) ∈ M.splitSucc m s 0 i c.sp a := by
  constructor
  · rintro ⟨l, hl, hn⟩
    rcases c.mem_succ.mp hl with h | ⟨i, a, hi, h⟩
    · exact Or.inl ⟨l, h, by rw [← c.stepName_acts h]; exact hn⟩
    · rw [c.stepName_split h, hi] at hn
      exact Or.inr ⟨i, a, hi, Option.some.inj hn, l, h⟩
  · rintro (⟨l, h, hn⟩ | ⟨i, a, hi, rfl, l, h⟩)
    · exact ⟨l, c.mem_succ.mpr (Or.inl h), by rw [c.stepName_acts h]; exact hn⟩
    · exact ⟨l, c.mem_succ.mpr (Or.inr ⟨i, a, hi, h⟩), by rw [c.stepName_split h, hi]; rfl⟩

/-- A built action steps as the model's steps by its name. -/
theorem SCtx.step_named (c : SCtx M T β) {s : State} (hI : c.Inv s) {b : Action}
    (hb : b ∈ T.acts) (t : Built.State) :
    t ∈ stepOf T b (c.enc s) ↔
      ∃ t0, (∃ l, (l, t0) ∈ M.succ β.intMax s ∧ M.stepName l = some b.name) ∧ t = c.enc t0 := by
  simp only [c.named_iff]
  by_cases hstep : ∃ (i : Nat) (a : Act), c.sp.steps[i]? = some a ∧ b.name = a.name
  · obtain ⟨i, a, hi, hn⟩ := hstep
    have hf : T.acts.find? (·.name == a.name) = some b := by
      rw [← hn]; exact find?_name (name := (·.name)) c.tnames hb
    rw [c.step_n hI hi hf]
    constructor
    · rintro ⟨t0, hl, rfl⟩; exact ⟨t0, Or.inr ⟨i, a, hi, hn.symm, hl⟩, rfl⟩
    · rintro ⟨t0, ⟨l, -, hl⟩ | ⟨i', a', hi', hn', hl⟩, rfl⟩
      · cases hj : M.acts[l.act]? with
        | none => rw [hj] at hl; cases hl
        | some a'' =>
          rw [hj] at hl
          simp only [Option.map_some, Option.some.injEq] at hl
          exact absurd (hl.trans hn) (c.name_acts_ne hj hi)
      · have := c.name_steps_inj hi' hi (hn'.trans hn)
        subst this
        rw [hi] at hi'; cases hi'
        exact ⟨t0, hl, rfl⟩
  · have hn : ∀ a ∈ c.sp.steps, b.name ≠ a.name := by
      intro a ha he
      obtain ⟨i, hi⟩ := List.mem_iff_getElem?.mp ha
      exact hstep ⟨i, a, hi, he⟩
    rw [c.step_ord hI hb hn]
    constructor
    · rintro ⟨t0, hl, rfl⟩; exact ⟨t0, Or.inl hl, rfl⟩
    · rintro ⟨t0, hl | ⟨i, a, hi, hn', -⟩, rfl⟩
      · exact ⟨t0, hl, rfl⟩
      · exact absurd ⟨i, a, hi, hn'.symm⟩ hstep

/-- Some built action has the name of each step of the model. -/
theorem SCtx.built_of_named (c : SCtx M T β) {m : Nat} {s t0 : State} {n : String}
    (h : ∃ l, (l, t0) ∈ M.succ m s ∧ M.stepName l = some n) :
    ∃ b ∈ T.acts, b.name = n := by
  have hfind : ∀ {a : Act} {b : Action}, T.acts.find? (·.name == a.name) = some b →
      b ∈ T.acts ∧ b.name = a.name := fun hf =>
    ⟨List.mem_of_find?_eq_some hf, by simpa using List.find?_some hf⟩
  rcases c.named_iff.mp h with ⟨l, -, hn⟩ | ⟨i, a, hi, rfl, -⟩
  · cases hj : M.acts[l.act]? with
    | none => rw [hj] at hn; cases hn
    | some a =>
      rw [hj] at hn
      obtain ⟨b, hf, -⟩ := c.ok (c.acts_mem (List.mem_of_getElem? hj))
      obtain ⟨hb, hbn⟩ := hfind hf
      exact ⟨b, hb, hbn.trans (by simpa using hn)⟩
  · obtain ⟨b, hf, -⟩ := c.act hi
    exact ⟨b, hfind hf⟩

/-- The built initial states are the encodings of the model's. -/
theorem SCtx.inits_enc (c : SCtx M T β) (t : Built.State) :
    t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = c.enc s := by
  have hcol : ∀ s ∈ M.inits β,
      c.cols s = (List.range (c.k - 1)).map fun i => List.replicate (c.slotsAt i) 0 := by
    intro s hs
    have hI := c.inv_init hs
    have hr := init_runs hs
    apply List.ext_getElem (by simp [SCtx.cols, c.length_runEnts])
    intro i h1 h2
    have hi : i < c.k - 1 := by simpa using h2
    obtain ⟨a, ha, hre⟩ := c.runEnts_get hi
    obtain ⟨-, bA, -, hbA, -⟩ := c.var ha (by omega)
    obtain ⟨en, hen⟩ := ent_of_bent hbA
    obtain ⟨_, -, hab⟩ := c.ok (c.mem_step ha)
    obtain ⟨e', he'⟩ := ent_of_actOk1 hab
    have hm := ment_of_bent c.checked.mnames hbA
    have hlen := (hI.1 bA en a.ent e' hen hm he').2.1
    rw [length_rows_erase] at hlen
    have hsl : c.slotsAt i = en.slots := by simp [SCtx.slotsAt, ha, hbA, hen]
    have hget : (c.cols s)[i] = runCol a.ent s := by
      have : (c.cols s)[i]? = some (runCol a.ent s) := by
        simp [SCtx.cols, List.getElem?_map, hre]
      exact Option.some.inj ((List.getElem?_eq_getElem h1).symm.trans this)
    rw [hget]
    simp only [List.getElem_map, List.getElem_range, hsl]
    rw [List.eq_replicate_iff]
    refine ⟨by rw [length_runCol, hlen], fun x hx => ?_⟩
    obtain ⟨r, hr', rfl⟩ := List.mem_map.mp hx
    simp [Row.run, hr _ r hr']
  rw [c.inits, List.mem_map]
  constructor
  · rintro ⟨t0, ht0, rfl⟩
    obtain ⟨s, hs, rfl⟩ := (inits_enc1 c.hc1 t0).mp ht0
    rw [inits_MS] at hs
    exact ⟨s, hs, by rw [SCtx.enc, hcol s hs]; rfl⟩
  · rintro ⟨s, hs, rfl⟩
    exact ⟨_, (inits_enc1 c.hc1 _).mpr ⟨s, by rw [inits_MS]; exact hs, rfl⟩,
      by rw [SCtx.enc, hcol s hs]; rfl⟩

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
        rcases c.mem_succ.mp hst with h | ⟨i, a, hi, h⟩
        · rw [c.stepName_acts h]
          obtain ⟨a, ha, -⟩ := (c.succActs_iff l.act).mp ⟨l, h, rfl⟩
          exact ⟨a.name, by rw [ha]; rfl⟩
        · rw [c.stepName_split h, hi]; exact ⟨_, rfl⟩
      obtain ⟨n, hn⟩ := hn
      exact LTS.Reach.step (ih ⟨s0, hs, rfl⟩) ((hstep s0 hs n _).mpr ⟨t0, ⟨l, hst, hn⟩, rfl⟩)

/-! ## One to one on the reachable states -/

theorem eq_of_eraseK {E : List Nat} {s s' : State} (hR : RunInvK E s) (hR' : RunInvK E s')
    (he : eraseS s = eraseS s') (hc : ∀ e ∈ E, runCol e s = runCol e s') : s = s' := by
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
    by_cases hE : e ∈ E
    · rw [run_eq_runs (hR.runs e k), run_eq_runs (hR'.runs e k), ← getD_runCol, ← getD_runCol,
        hc e hE]
    · rw [hR.ne hE, hR'.ne hE]
  generalize s.row e k = r at hx hruns
  generalize s'.row e k = r' at hx hruns
  cases r; cases r'
  simp_all [eraseRow]

theorem length_markRows (v : Nat) :
    ∀ (bound : List (Nat × Nat)) (t : State), (markRows v bound t).length = t.length
  | [], _ => rfl
  | (x, j) :: bound, t => by
    rw [markRows_cons, length_markRows v bound]
    simp [State.put]

theorem SCtx.length_reach (c : SCtx M T β) {s : State} (h : (M.lts β).Reach s) :
    s.length = M.ents.length := by
  induction h with
  | init h => exact length_init (check1_core1 c.hc1) (by rw [inits_MS]; exact h)
  | @step s0 l t0 _ hst ih =>
    rcases c.mem_succ.mp hst with h | ⟨n, a, hna, h⟩
    · obtain ⟨a, -, e, -, k, -, -, os, -, r, -, rfl⟩ := (c.succActs_iff l.act).mp ⟨l, h, rfl⟩
      simpa [State.put] using ih
    · have ha := c.mem_step hna
      obtain ⟨e, -, i, -, -, -, os, -, r, -, js, -, -, rfl⟩ :=
        (mem_splitN c.hnd (c.guards ha) (c.copies ha)).mp ⟨l, h⟩
      rw [length_markRows]
      simpa [State.put] using ih

theorem SCtx.enc_inj (c : SCtx M T β) {s s' : State} (hs : (M.lts β).Reach s)
    (hs' : (M.lts β).Reach s') (h : c.enc s = c.enc s') : s = s' := by
  have hI := c.inv_reach hs
  have hI' := c.inv_reach hs'
  unfold SCtx.enc at h
  obtain ⟨h1, h2⟩ := List.append_inj h (by rw [c.length_enc1, c.length_enc1])
  apply eq_of_eraseK hI.2 hI'.2 _
  · intro e he
    obtain ⟨i, hi⟩ := List.mem_iff_getElem?.mp he
    have := congrArg (·[i]?) h2
    simp only [SCtx.cols, List.getElem?_map, hi, Option.map_some, Option.some.injEq] at this
    exact this
  rw [← enc1_erase s, ← enc1_erase s'] at h1
  exact enc1_inj c.checked.base hI.1 hI'.1 (by simp [eraseS, c.length_reach hs]; rfl)
    (by simp [eraseS, c.length_reach hs']; rfl) h1

end Thm

/-- The first run var of a built system with a split use case of `M`. -/
def runFrom (M : Model) (T : TS) : Nat :=
  T.vars.length - (((M.splits.head?).map (·.steps.length)).getD 0 - 1)

/-- The entities of a split use case's steps but the last. -/
def runEntsOf (M : Model) : List Nat :=
  match M.splits.head? with
  | some sp => (sp.steps.take (sp.steps.length - 1)).map (·.ent)
  | none => []

/-- The encoding of a model state of `Coreₛ`: `enc1` of the model without the split (`MS`) in
the built system without the run vars (`TSk`), with the run column of each step's entity but
the last appended. -/
def encS (M : Model) (T : TS) (s : State) : Built.State :=
  enc1 (MS M) (TSk T (runFrom M T)) s ++ (runEntsOf M).map (runCol · s)

theorem SCtx.enc_eq {M : Model} {T : TS} {β : Bounds} (c : SCtx M T β) : c.enc = encS M T := by
  funext s
  simp [SCtx.enc, encS, SCtx.cols, SCtx.runEnts, SCtx.r0, SCtx.k, runFrom, runEntsOf, c.hspl]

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
