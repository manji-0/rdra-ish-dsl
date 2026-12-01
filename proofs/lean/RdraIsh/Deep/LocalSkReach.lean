import RdraIsh.Deep.LocalSkSound
import RdraIsh.Deep.LocalSReach
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The reachable graphs of split use cases of any number of steps

docs/design/lean-deep-compile.md, "Split use cases". The encoding `encSk` of a model state is
`enc1` of the model without the split in the built system without the run vars, with a run
column per step but the last appended: the run marks of that step's entity. A reachable state's
rows carry no run mark but on the entities of the steps but the last, where a row that is not
absent may carry one mark (`RunInvK`).
-/

namespace RdraIsh.Deep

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
def SKCtx.runEnts (c : SKCtx M T β) : List Nat := (c.sp.steps.take (c.k - 1)).map (·.ent)

/-- The run columns of a model state. -/
def SKCtx.cols (c : SKCtx M T β) (s : State) : List (List Nat) := c.runEnts.map (runCol · s)

/-- The encoding of a model state: `enc1` of the model without the split in the built system
without the run vars, and the run columns. -/
def SKCtx.enc (c : SKCtx M T β) (s : State) : Built.State :=
  enc1 (MS M) (TSk T c.r0) s ++ c.cols s

/-- The invariant of a split use case: `Inv1` of the model without the split, of the rows
without their run marks; and `RunInvK`. -/
def SKCtx.Inv (c : SKCtx M T β) (s : State) : Prop :=
  Inv1 (MS M) (TSk T c.r0) β.intMax (eraseS s) ∧ RunInvK c.runEnts s

theorem SKCtx.checked (c : SKCtx M T β) : Checked1 (MS M) (TSk T c.r0) β := Checked1.of c.hc1

theorem SKCtx.core (c : SKCtx M T β) : Core1 (MS M) := c.checked.core

theorem SKCtx.acts_MS (c : SKCtx M T β) : (MS M).acts = M.acts ++ c.sp.steps := by
  simp [MS, c.hspl]

theorem SKCtx.idx (c : SKCtx M T β) (n : Nat) :
    (MS M).acts[M.acts.length + n]? = c.sp.steps[n]? := by
  rw [c.acts_MS, List.getElem?_append_right (by omega)]
  simp

theorem SKCtx.mem_step (c : SKCtx M T β) {n : Nat} {a : Act} (h : c.sp.steps[n]? = some a) :
    a ∈ (MS M).acts := List.mem_of_getElem? (by rw [c.idx]; exact h)

theorem SKCtx.acts_mem (c : SKCtx M T β) {a : Act} (ha : a ∈ M.acts) : a ∈ (MS M).acts := by
  rw [c.acts_MS]; exact List.mem_append_left _ ha

theorem SKCtx.guards (c : SKCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [] := c.core.guards a ha

theorem SKCtx.copies (c : SKCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
    ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none := c.core.copies a ha

theorem SKCtx.length_enc1 (c : SKCtx M T β) (s : State) :
    (enc1 (MS M) (TSk T c.r0) s).length = c.r0 := by
  simp only [enc1, zmap_length, enc_length, TSk, List.length_take]
  have := c.run.le
  omega

theorem find?_TSk (r0 : Nat) (T : TS) (n : String) :
    (TSk T r0).acts.find? (·.name == n) = (T.acts.find? (·.name == n)).map (stripRunK r0) := by
  simp only [TSk, List.find?_map]
  rfl

/-- The built action of a model action without the split, without the run vars. -/
theorem SKCtx.ok (c : SKCtx M T β) {a : Act} (ha : a ∈ (MS M).acts) :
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
theorem SKCtx.mem_succ (c : SKCtx M T β) {m : Nat} {s t : State} {l : Label} :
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

theorem SKCtx.stepName_acts (c : SKCtx M T β) {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succActs m s) : M.stepName l = (M.acts[l.act]?).map (·.name) := by
  have := succActs_label (fun a ha => c.core.other a (c.acts_mem ha)) h
  simp [Model.stepName, this]

theorem SKCtx.stepName_split (c : SKCtx M T β) {m : Nat} {s t : State} {l : Label} {n : Nat}
    {a : Act} (h : (l, t) ∈ M.splitSucc m s 0 n c.sp a) :
    M.stepName l = (c.sp.steps[n]?).map (·.name) := by
  obtain ⟨h1, h2⟩ := splitSucc_label h
  simp only [Model.stepName, h2, h1, c.hspl]
  simp [show ¬ (1000 + n < 1000) by omega]

/-- The steps of the use cases labelled with action `j`. -/
theorem SKCtx.succActs_iff (c : SKCtx M T β) {m : Nat} {s t : State} (j : Nat) :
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
theorem SKCtx.inv_erase (c : SKCtx M T β) {s : State}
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

theorem SKCtx.cols_post (c : SKCtx M T β) {s : State} (hR : RunInvK c.runEnts s) {a : Act}
    {k : Nat} (hk : k ∈ a.slots s) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none)
    {m : Nat} {e : Ent} {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hr : r ∈ a.post m e rowHolds pv os (s.row a.ent k)) :
    c.cols (s.put a.ent k r) = c.cols s := by
  simp only [SKCtx.cols, runCol_postK hR hk hcp hr]

theorem SKCtx.tnames (c : SKCtx M T β) : (T.acts.map (·.name)).Nodup' = true := by
  have := c.checked.anames
  simpa [TSk, List.map_map, Function.comp_def, stripRunK] using this

/-- A built action that is no step's. -/
theorem SKCtx.other (c : SKCtx M T β) {b : Action} (hb : b ∈ T.acts)
    (hn : ∀ a ∈ c.sp.steps, b.name ≠ a.name) :
    (∀ g ∈ b.guards, g.readsFrom c.r0 = false) ∧ (∀ x ∈ b.effects, x.runFrom c.r0 = false) ∧
      ∀ p ∈ b.params, notEarlier p = true := by
  have ho := (List.all_eq_true.mp c.hother) b hb
  have hany : c.sp.steps.any (·.name == b.name) = false := by
    simp only [List.any_eq_false, beq_iff_eq]
    exact fun a ha he => hn a ha he.symm
  simp only [hany, Bool.false_or, Bool.and_eq_true, List.all_eq_true, Bool.not_eq_true'] at ho
  exact ⟨ho.1.1, ho.1.2, ho.2⟩

theorem SKCtx.strip_other (c : SKCtx M T β) {b : Action} (hb : b ∈ T.acts)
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
theorem SKCtx.step_other (c : SKCtx M T β) {b : Action} (hb : b ∈ T.acts)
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
theorem SKCtx.step_ord (c : SKCtx M T β) {s : State} (hI : c.Inv s) {b : Action}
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
  unfold SKCtx.enc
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

end RdraIsh.Deep
