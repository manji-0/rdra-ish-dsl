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

theorem eraseS_put_row {s : State} {e j : Nat} (hj : j < (s.rows e).length) :
    s.put e j (s.row e j) = s := by
  unfold State.put
  have he := State.lt_length_of_rows' hj
  have : (s.rows e).set j (s.row e j) = s.rows e := by
    simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hj]
  rw [this]
  simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem he]

/-! ## A one-row action without keys -/

section NoKeys

variable {M : Model} {T : TS} {β : Bounds}

theorem ownerChoices_nokeys {a : Act} {e : Ent} (hk : e.keys = []) (s : State) :
    a.ownerChoices e s = [[]] := by
  unfold Act.ownerChoices
  split <;> simp [hk, cartesian, Ent.baseOwners]

/-- The params of the built action of a one-row action of an entity without keys: its row's. -/
theorem params_nokeys {m : Nat} {a : Act} {b : Built.Action}
    (hab : actOk1 M T m a b = true) {e : Ent} (he : M.ents[a.ent]? = some e)
    (hk : e.keys = []) :
    ∃ bi en, bent M T a.ent = some bi ∧ T.ent? bi = some en ∧
      b.params = [⟨bi, if a.kind = .create then .new else .existing⟩] := by
  have hab' := hab
  unfold actOk1 at hab'
  cases hbi : bent M T a.ent with
  | none => simp [he, hbi] at hab'
  | some bi =>
  obtain ⟨en, hen⟩ := ent_of_bent hbi
  simp only [he, hbi, Bool.and_eq_true] at hab'
  obtain ⟨hkey, hrow⟩ := hab'
  have hloc : Built.Action.local T bi a.kind (strip T b) = true := by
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
  refine ⟨bi, en, rfl, hen, ?_⟩
  rw [hbp, hp0]
  have hP0 : P = [] := by
    by_cases hcr : a.kind = .create
    · obtain ⟨hplen, -⟩ := keyOk_create hkey hcr
      simp only [hbp, hk, List.filter_nil, List.length_nil] at hplen
      cases P with
      | nil => rfl
      | cons q Q => simp [List.zipIdx_cons] at hplen
    · obtain ⟨hP, -⟩ := keyOk_other hkey hcr
      cases P with
      | nil => rfl
      | cons q Q => simp [hbp, List.zipIdx_cons] at hP
  rw [hP0]

/-- The built action of a one-row action without keys under one binding, from the encoding of
a state whose rows without their run marks satisfy `Inv1`. -/
theorem bind_nokeys (hc : Base1 M T β) {s : State} (hI : Inv1 M T β.intMax (eraseS s))
    {a : Act} (ha : a ∈ M.acts) {b : Built.Action} (hab : actOk1 M T β.intMax a b = true)
    {e : Ent} (he : M.ents[a.ent]? = some e) (hk : e.keys = []) {k : Nat} (hks : k ∈ a.slots s)
    (t : Built.State) :
    t ∈ (T.effects b [k] (enc1 M T s)).filter
        (fun t => b.guards.all fun g => T.eval (enc1 M T s) t [k] [] g) ↔
      (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) [] (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  obtain ⟨bi, en, hbi, hen, -⟩ := params_nokeys hab he hk
  have hks' : k ∈ a.slots (eraseS s) := by rw [slots_erase]; exact hks
  have h := bind_step1 hc hI ha hab he hbi hen hks' [] (fun _ => by simp [hk]) (fun _ => rfl) t
  have hos : (if a.kind = .create then fillOwners e.keys [] else e.baseOwners) = [] := by
    split <;> simp [hk, fillOwners, Ent.baseOwners]
  rw [enc1_erase, hos, deleteOk_erase, row_erase] at h
  rw [h]
  have hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none := hc.core.copies a ha
  constructor
  · rintro ⟨hd, r', hr', rfl⟩
    obtain ⟨r, hr, rfl⟩ := (post_erase hcp _ r').mp hr'
    exact ⟨hd, r, hr, by rw [← put_erase, enc1_erase]⟩
  · rintro ⟨hd, r, hr, rfl⟩
    exact ⟨hd, eraseRow r, (post_erase hcp _ _).mpr ⟨r, hr, rfl⟩, by rw [← put_erase, enc1_erase]⟩

/-- The built action of a one-row action without keys, over all bindings. -/
theorem act_nokeys (hc : Base1 M T β) {s : State} (hI : Inv1 M T β.intMax (eraseS s))
    {a : Act} (ha : a ∈ M.acts) {b : Built.Action} (hab : actOk1 M T β.intMax a b = true)
    {e : Ent} (he : M.ents[a.ent]? = some e) (hk : e.keys = []) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ k ∈ a.slots s, (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) [] (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  obtain ⟨bi, en, hbi, hen, hbp⟩ := params_nokeys hab he hk
  have hm := ment_of_bent hc.mnames hbi
  have hcand := candidates_row hc hI he hbi hen
  rw [slots_erase, enc1_erase] at hcand
  simp only [stepOf, hbp, TS.bindings, List.foldr_cons, List.foldr_nil, hcand,
    List.mem_flatMap, List.mem_map, List.mem_singleton]
  constructor
  · rintro ⟨_, ⟨k, hks, _, rfl, rfl⟩, ht⟩
    exact ⟨k, hks, (bind_nokeys hc hI ha hab he hk hks t).mp ht⟩
  · rintro ⟨k, hks, h⟩
    exact ⟨[k], ⟨k, hks, _, rfl, rfl⟩, (bind_nokeys hc hI ha hab he hk hks t).mpr h⟩

end NoKeys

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

theorem SCtx.keys (c : SCtx M T β) {a : Act} {e : Ent} (he : M.ents[a.ent]? = some e) :
    e.keys = [] := c.hkeys e (List.mem_of_getElem? he)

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
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
        ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) [] (s.row a.ent k), t = s.put a.ent k r := by
  by_cases hj : j < M.acts.length
  · rw [succActs_MS hj, succ_core1_label c.core j, MS_acts_lt hj]
    constructor
    · rintro ⟨a, ha, e, he, k, hk, hd, os, hos, r, hr, rfl⟩
      rw [ownerChoices_nokeys (c.keys he)] at hos
      simp only [List.mem_singleton] at hos
      subst hos
      exact ⟨a, ha, e, he, k, hk, hd, r, hr, rfl⟩
    · rintro ⟨a, ha, e, he, k, hk, hd, r, hr, rfl⟩
      exact ⟨a, ha, e, he, k, hk, hd, [], by rw [ownerChoices_nokeys (c.keys he)]; simp,
        r, hr, rfl⟩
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
    (hk : k ∈ a.slots s) (hd : a.kind = .delete → M.deleteOk s a.ent k = true) {r : Row}
    (hr : r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) [] (s.row a.ent k)) :
    Inv1 (MS M) (TS0 T c.rv) β.intMax (eraseS (s.put a.ent k r)) := by
  have hcp := c.copies (List.mem_of_getElem? hj)
  obtain ⟨l, hl, -⟩ := (succ_core1_label c.core (m := β.intMax) (s := eraseS s)
    (t := eraseS (s.put a.ent k r)) j).mpr
    ⟨a, hj, e, he, k, by rw [slots_erase]; exact hk, by rw [deleteOk_erase]; exact hd, [],
      by rw [ownerChoices_nokeys (c.keys he)]; simp, eraseRow r,
      by rw [row_erase]; exact (post_erase hcp _ _).mpr ⟨r, hr, rfl⟩, put_erase _ _ _ _⟩
  exact inv_succ1 c.checked.base hI hl

end Inv

end RdraIsh.Deep
