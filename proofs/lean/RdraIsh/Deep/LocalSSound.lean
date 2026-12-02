import RdraIsh.Deep.LocalSModel
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The built steps of a split use case of any number of steps

docs/design/lean-deep-compile.md, "Split use cases". What `checkS` gives (`SCtx`), and step
`n`'s built action under one binding: where its run guards hold on the run columns, it steps as
its stripped action, and sets the run columns as its run assignments say (`stepN_bind`).
-/

namespace RdraIsh.Deep

/-! ## Lists that agree pointwise -/

theorem all2_mem {α β : Type} {f : α → β → Bool} :
    ∀ {xs : List α} {ys : List β}, all2 f xs ys = true → ∀ x ∈ xs, ∃ y ∈ ys, f x y = true
  | [], [], _, x, hx => by simp at hx
  | [], _ :: _, h, _, _ => by simp [all2] at h
  | _ :: _, [], h, _, _ => by simp [all2] at h
  | a :: as, b :: bs, h, x, hx => by
    simp only [all2, Bool.and_eq_true] at h
    rcases List.mem_cons.mp hx with rfl | hx
    · exact ⟨b, List.mem_cons_self .., h.1⟩
    · obtain ⟨y, hy, hf⟩ := all2_mem h.2 x hx
      exact ⟨y, List.mem_cons_of_mem _ hy, hf⟩

theorem all2_all {α β : Type} {f : α → β → Bool} {F : α → Bool} {G : β → Bool} :
    ∀ {xs : List α} {ys : List β}, (∀ x, ∀ y ∈ ys, f x y = true → F x = G y) →
      all2 f xs ys = true → xs.all F = ys.all G
  | [], [], _, _ => rfl
  | [], _ :: _, _, h => by simp [all2] at h
  | _ :: _, [], _, h => by simp [all2] at h
  | a :: as, b :: bs, hFG, h => by
    simp only [all2, Bool.and_eq_true] at h
    simp only [List.all_cons, hFG a b (List.mem_cons_self ..) h.1,
      all2_all (fun x y hy => hFG x y (List.mem_cons_of_mem _ hy)) h.2]

/-! ## The run assignments -/

theorem runsAfterK_filter (r0 : Nat) (bd : List Nat) :
    ∀ (xs : List Eff) (Rs : List (List Nat)),
      runsAfterK r0 bd xs Rs = runsAfterK r0 bd (xs.filter (·.runFrom r0)) Rs
  | [], _ => rfl
  | x :: xs, Rs => by
    by_cases hx : x.runFrom r0 = true
    · simp only [List.filter_cons, hx, ↓reduceIte, runsAfterK, List.foldl_cons]
      exact runsAfterK_filter r0 bd xs _
    · have hx' : x.runFrom r0 = false := by simpa using hx
      simp only [List.filter_cons, hx', Bool.false_eq_true, ↓reduceIte, runsAfterK,
        List.foldl_cons, runStepK_ne hx']
      exact runsAfterK_filter r0 bd xs Rs

/-- The run columns after run assignments given as `(var, param, mark)`. -/
def specFold (r0 : Nat) (P : List Nat) (specs : List (Nat × Nat × Nat))
    (Rs : List (List Nat)) : List (List Nat) :=
  specs.foldl (fun Rs (v, p, y) => setCol Rs (v - r0) (P.getD p 0) y) Rs

theorem runsAfterK_spec {r0 : Nat} {bd : List Nat} :
    ∀ {xs : List Eff} {specs : List (Nat × Nat × Nat)} (Rs : List (List Nat)),
      all2 (fun e (v, p, x) => isRunAssign v p x e) xs specs = true →
      (∀ sp ∈ specs, r0 ≤ sp.1) →
      runsAfterK r0 bd xs Rs = specFold r0 bd specs Rs
  | [], [], _, _, _ => rfl
  | [], _ :: _, _, h, _ => by simp [all2] at h
  | _ :: _, [], _, h, _ => by simp [all2] at h
  | x :: xs, (v, p, y) :: specs, Rs, h, hv => by
    simp only [all2, Bool.and_eq_true] at h
    have hx : x = .assign v p (.lit y) := by
      obtain ⟨h1, -⟩ := h
      match x, h1 with
      | .assign v' q (.lit y'), h1 =>
        simp only [isRunAssign, Bool.and_eq_true, beq_iff_eq] at h1
        obtain ⟨⟨rfl, rfl⟩, rfl⟩ := h1
        rfl
    subst hx
    have hv0 : r0 ≤ v := hv (v, p, y) (List.mem_cons_self ..)
    simp only [runsAfterK, specFold, List.foldl_cons, runStepK, hv0, ↓reduceIte] at *
    exact runsAfterK_spec _ h.2 fun sp hsp => hv sp (List.mem_cons_of_mem _ hsp)

theorem runAssignsK_of {r0 : Nat} {xs : List Eff} {specs : List (Nat × Nat × Nat)}
    (h : all2 (fun e (v, p, x) => isRunAssign v p x e) (xs.filter (·.runFrom r0)) specs = true)
    (hv : ∀ sp ∈ specs, r0 ≤ sp.1) : RunAssignsK r0 xs := by
  intro x hx hxr
  obtain ⟨⟨v, p, y⟩, hsp, hf⟩ := all2_mem h x (List.mem_filter.mpr ⟨hx, hxr⟩)
  have hv0 : r0 ≤ v := hv _ hsp
  match x, hf with
  | .assign v' q (.lit y'), hf =>
    simp only [isRunAssign, Bool.and_eq_true, beq_iff_eq] at hf
    obtain ⟨⟨rfl, rfl⟩, rfl⟩ := hf
    exact ⟨v' - r0, q, y', by rw [Nat.add_sub_cancel' hv0]⟩

/-! ## The run guards -/

/-- The guard `run(param p) == x` of a run var of an enumeration reads its column at the
param's slot. -/
theorem eval_runGuardK {T : TS} {r0 : Nat} {S0 t : Built.State} (hl : S0.length = r0)
    (Rs : List (List Nat)) {P B : List Nat} {i p x : Nat} {xv : Var}
    (hx : T.var? (r0 + i) = some xv) (hd : ∃ vs, xv.dom = .enum vs)
    {g : Pred} (hg : isRunGuard (r0 + i) p x g = true) :
    T.eval (S0 ++ Rs) t P B g = ((Rs.getD i []).getD (P.getD p 0) 0 == x) := by
  obtain ⟨vs, hdom⟩ := hd
  match g, hg with
  | .cmp (.slot v (.param q)) .eq (.lit y), hg =>
    simp only [isRunGuard, Bool.and_eq_true, beq_iff_eq] at hg
    obtain ⟨⟨rfl, rfl⟩, rfl⟩ := hg
    simp only [TS.eval, TS.operand, TS.slotAt, getV_app_ge hl, hx, Option.map_some, hdom,
      compareOps, numericDom, Dom.numeric]
    simp [Built.ordered]
    rw [Bool.eq_iff_iff, beq_iff_eq, beq_iff_eq]
    exact Nat.compare_eq_eq

/-! ## What `checkS` gives -/

section Ctx

variable {M : Model} {T : TS} {β : Bounds}

/-- What `checkS` gives. -/
structure SCtx (M : Model) (T : TS) (β : Bounds) where
  sp : Split
  hspl : M.splits = [sp]
  hk : 2 ≤ sp.steps.length
  hle : sp.steps.length - 1 ≤ T.vars.length
  hnd : (sp.steps.map (·.ent)).Nodup' = true
  hnames : ((MS M).acts.map (·.name)).Nodup' = true
  hvars : ((sp.steps.take (sp.steps.length - 1)).zipIdx.all fun (a, s) =>
    runVarOk M T (T.vars.length - (sp.steps.length - 1)) sp.steps.length sp s a) = true
  hents : (T.ents.all fun en => en.exists < T.vars.length - (sp.steps.length - 1) &&
    en.columns.all (· < T.vars.length - (sp.steps.length - 1))) = true
  hacts : (sp.steps.zipIdx.all fun (a, n) =>
    match T.acts.find? (·.name == a.name) with
    | some b => stepOkK M T (T.vars.length - (sp.steps.length - 1)) sp.steps.length sp n a b
    | none => false) = true
  hother : (T.acts.all fun b => sp.steps.any (·.name == b.name) ||
    (b.guards.all (!·.readsFrom (T.vars.length - (sp.steps.length - 1))) &&
      b.effects.all (!·.runFrom (T.vars.length - (sp.steps.length - 1))) &&
      b.params.all notEarlier)) = true
  hcopies : ((MS M).acts.all fun a => a.writes.all (·.choices.all (·.copy.isNone))) = true
  hc2 : check2 (MS M) (TSk T (T.vars.length - (sp.steps.length - 1))) β = true

theorem SCtx.of (h : checkS M T β = true) : Nonempty (SCtx M T β) := by
  unfold checkS at h
  split at h
  · rename_i sp hspl
    simp only [Bool.and_eq_true, decide_eq_true_eq] at h
    obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨hk, hle⟩, hnd⟩, hnames⟩, hvars⟩, hents⟩, hacts⟩, hother⟩, hcp⟩, hc2⟩ := h
    exact ⟨⟨sp, hspl, hk, hle, hnd, hnames, hvars, hents, hacts, hother, hcp, hc2⟩⟩
  · simp at h

/-- The number of steps. -/
def SCtx.k (c : SCtx M T β) : Nat := c.sp.steps.length

/-- The first run var. -/
def SCtx.r0 (c : SCtx M T β) : Nat := T.vars.length - (c.sp.steps.length - 1)

theorem SCtx.run (c : SCtx M T β) : RunVarK T c.r0 := by
  refine ⟨by simp [SCtx.r0], fun e en hen => ?_⟩
  have hm : en ∈ T.ents := by
    simp only [TS.ent?] at hen
    exact List.mem_of_getElem? hen
  have := (List.all_eq_true.mp c.hents) en hm
  simp only [Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true] at this
  exact ⟨this.1, this.2⟩

/-- The run var of step `s`'s entity. -/
theorem SCtx.var (c : SCtx M T β) {s : Nat} {a : Act} (ha : c.sp.steps[s]? = some a)
    (hs : s + 1 < c.k) :
    ∃ x bA, T.var? (c.r0 + s) = some x ∧ bent M T a.ent = some bA ∧ x.kind = .run bA c.sp.name ∧
      x.base = 0 ∧ x.start = .base ∧ ∃ vs, x.dom = .enum vs := by
  have hm : (a, s) ∈ (c.sp.steps.take (c.sp.steps.length - 1)).zipIdx := by
    rw [List.mem_zipIdx_iff_getElem?, List.getElem?_take]
    simp only [SCtx.k] at hs
    rw [if_pos (by omega)]
    exact ha
  have := (List.all_eq_true.mp c.hvars) _ hm
  simp only [runVarOk] at this
  split at this
  · rename_i x bA hx hbA
    simp only [Bool.and_eq_true, beq_iff_eq] at this
    obtain ⟨⟨⟨hk, hb⟩, hst⟩, hd⟩ := this
    refine ⟨x, bA, hx, hbA, hk, hb, hst, ?_⟩
    split at hd
    · exact ⟨_, by assumption⟩
    · cases hd
  · cases this

/-- The built action of each step. -/
theorem SCtx.act (c : SCtx M T β) {n : Nat} {a : Act} (ha : c.sp.steps[n]? = some a) :
    ∃ b, T.acts.find? (·.name == a.name) = some b ∧ stepOkK M T c.r0 c.k c.sp n a b = true := by
  have := (List.all_eq_true.mp c.hacts) (a, n) (List.mem_zipIdx_iff_getElem?.mpr ha)
  simp only at this
  split at this
  · exact ⟨_, by assumption, this⟩
  · cases this

end Ctx

/-! ## A step's built action under one binding -/

section Step

variable {M : Model} {T : TS} {β : Bounds}

/-- What `stepOkK` gives. -/
structure StepOk (M : Model) (T : TS) (r0 k : Nat) (sp : Split) (n : Nat) (a : Act)
    (b : Action) : Prop where
  hn : n ≤ b.params.length
  hdrop : b.params.drop (b.params.length - n) = earlierParams M T sp n
  htake : ((b.params.take (b.params.length - n)).all notEarlier) = true
  hG : all2 (fun g (v, p, x) => isRunGuard v p x g) (b.guards.filter (·.readsFrom r0))
    (runGuardsK r0 (b.params.length - n) n k a.kind) = true
  hE : all2 (fun e (v, p, x) => isRunAssign v p x e) (b.effects.filter (·.runFrom r0))
    (runAssignsK r0 (b.params.length - n) n k) = true
  he : (b.effects.all fun x => x.runFrom r0 || (effBinds x).all (· < b.params.length - n)) = true
  hg : (b.guards.all fun g => g.readsFrom r0 || g.params.all (· < b.params.length - n)) = true

theorem StepOk.of {r0 k : Nat} {sp : Split} {n : Nat} {a : Act} {b : Action}
    (h : stepOkK M T r0 k sp n a b = true) : StepOk M T r0 k sp n a b := by
  simp only [stepOkK, Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨⟨hn, hdrop⟩, htake⟩, hG⟩, hE⟩, he⟩, hg⟩ := h
  exact ⟨hn, hdrop, htake, hG, hE, he, hg⟩

theorem earlierParams_earlier (M : Model) (T : TS) (sp : Split) (n : Nat) :
    (earlierParams M T sp n).filter notEarlier = [] := by
  simp [earlierParams, List.filter_map, notEarlier, Function.comp_def]

theorem StepOk.params {r0 k : Nat} {sp : Split} {n : Nat} {a : Act} {b : Action}
    (h : StepOk M T r0 k sp n a b) :
    (stripRunK r0 b).params = b.params.take (b.params.length - n) := by
  simp only [stripRunK]
  conv => lhs; rw [← List.take_append_drop (b.params.length - n) b.params]
  rw [List.filter_append, h.hdrop, earlierParams_earlier, List.append_nil]
  exact List.filter_eq_self.mpr fun p hp => (List.all_eq_true.mp h.htake) p hp

theorem runGuardsK_mem {r0 L n k : Nat} {kind : Kind} (hnk : n < k) {sp : Nat × Nat × Nat}
    (h : sp ∈ runGuardsK r0 L n k kind) : ∃ i, sp.1 = r0 + i ∧ i + 1 < k := by
  simp only [runGuardsK, List.mem_append, List.mem_map, List.mem_range] at h
  rcases h with h | ⟨s, hs, rfl⟩
  · split at h
    · rename_i hc
      simp only [Bool.and_eq_true, decide_eq_true_eq] at hc
      simp only [List.mem_singleton] at h
      subst h
      exact ⟨n, rfl, hc.1⟩
    · simp at h
  · exact ⟨s, rfl, by omega⟩

theorem runAssignsK_le {r0 L n k : Nat} {sp : Nat × Nat × Nat} (h : sp ∈ runAssignsK r0 L n k) :
    r0 ≤ sp.1 := by
  simp only [runAssignsK, List.mem_append, List.mem_map, List.mem_range] at h
  rcases h with h | ⟨s, hs, rfl⟩
  · split at h
    · simp only [List.mem_singleton] at h; subst h; simp
    · simp at h
  · simp

theorem getD_append_lt' {bd js : List Nat} {p : Nat} (hp : p < bd.length) :
    (bd ++ js).getD p 0 = bd.getD p 0 := by
  simp [List.getD_eq_getElem?_getD, List.getElem?_append_left hp]

/-- Step `n`'s built action under the binding `bd ++ js` of its own params and its earlier
rows: where its run guards hold on the run columns, it steps as its stripped action under `bd`,
and sets the run columns as its run assignments say. -/
theorem stepN_bind (c : SCtx M T β) {n : Nat} {a : Act} (hna : c.sp.steps[n]? = some a)
    {b : Action} (hok : StepOk M T c.r0 c.k c.sp n a b) {S0 : Built.State} (hl : S0.length = c.r0)
    (Rs : List (List Nat)) {bd js : List Nat} (hbd : bd.length = b.params.length - n)
    (t : Built.State) :
    t ∈ (T.effects b (bd ++ js) (S0 ++ Rs)).filter
        (fun t => b.guards.all fun g => T.eval (S0 ++ Rs) t (bd ++ js) [] g) ↔
      ((runGuardsK c.r0 (b.params.length - n) n c.k a.kind).all fun (v, p, x) =>
          (Rs.getD (v - c.r0) []).getD ((bd ++ js).getD p 0) 0 == x) = true ∧
      ∃ t0 ∈ ((TSk T c.r0).effects (stripRunK c.r0 b) bd S0).filter
          (fun t0 => (stripRunK c.r0 b).guards.all fun g => (TSk T c.r0).eval S0 t0 bd [] g),
        t = t0 ++ specFold c.r0 (bd ++ js) (runAssignsK c.r0 (b.params.length - n) n c.k) Rs := by
  have hnk : n < c.k := (List.getElem?_eq_some_iff.mp hna).1
  have hv : ∀ sp ∈ runAssignsK c.r0 (b.params.length - n) n c.k, c.r0 ≤ sp.1 :=
    fun _ h => runAssignsK_le h
  have hA := runAssignsK_of hok.hE hv
  have hra : runsAfterK c.r0 (bd ++ js) b.effects Rs =
      specFold c.r0 (bd ++ js) (runAssignsK c.r0 (b.params.length - n) n c.k) Rs := by
    rw [runsAfterK_filter]; exact runsAfterK_spec Rs hok.hE hv
  have he := List.all_eq_true.mp hok.he
  have hg := List.all_eq_true.mp hok.hg
  -- The effects without the run vars bind the step's own params alone.
  have hstrip : (TSk T c.r0).effects { b with
      effects := (b.effects.filter (!·.runFrom c.r0)) } (bd ++ js) S0 =
      (TSk T c.r0).effects (stripRunK c.r0 b) bd S0 := by
    symm
    apply effects_ren (σ := id) (fun p q h => h) S0
    · simp only [stripRunK, Built.Eff.ren_id, List.map_id']
    · intro x hx
      have hx' := List.mem_filter.mp hx
      have hb0 : (effBinds x).all (· < b.params.length - n) = true := by
        rcases Bool.or_eq_true _ _ ▸ he x hx'.1 with h | h
        · simp [h] at hx'
        · exact h
      refine ⟨fun p hp => ?_, fun p hp => ?_⟩
      · have : p < b.params.length - n := by simpa using (List.all_eq_true.mp hb0) p hp
        exact (getD_append_lt' (hbd ▸ this)).symm
      · have hpr : x.row? = some p := by simpa using hp
        have : p < b.params.length - n := by
          simpa using (List.all_eq_true.mp hb0) p (row_mem_effBinds hpr)
        simp only [hok.params, id]
        simp [List.getD_eq_getElem?_getD, List.getElem?_take, this,
          List.getElem?_eq_getElem (show p < b.params.length by omega)]
  have hguard : ∀ t0, t0.length = c.r0 →
      (((b.guards.filter fun g => !g.readsFrom c.r0)).all fun g =>
        T.eval (S0 ++ Rs) (t0 ++ specFold c.r0 (bd ++ js)
          (runAssignsK c.r0 (b.params.length - n) n c.k) Rs) (bd ++ js) [] g) =
      ((stripRunK c.r0 b).guards.all fun g => (TSk T c.r0).eval S0 t0 bd [] g) := by
    intro t0 htl
    simp only [stripRunK]
    apply all_congr_mem'
    intro g hgm
    have hgm' := List.mem_filter.mp hgm
    have hr : g.readsFrom c.r0 = false := by simpa using hgm'.2
    rw [eval_appK c.run hl htl Rs _ hr]
    have hp0 : g.params.all (· < b.params.length - n) = true := by
      rcases Bool.or_eq_true _ _ ▸ hg g hgm'.1 with h | h
      · rw [hr] at h; cases h
      · exact h
    have := eval_ren (T := TSk T c.r0) (S := S0) (t := t0) (σ := id) (P := bd ++ js) (P' := bd)
      g [] fun p hp => by
        have : p < b.params.length - n := by simpa using (List.all_eq_true.mp hp0) p hp
        exact (getD_append_lt' (hbd ▸ this)).symm
    rw [Built.Pred.ren_id] at this
    exact this.symm
  have hrg : ∀ t, ((b.guards.filter (·.readsFrom c.r0)).all fun g =>
      T.eval (S0 ++ Rs) t (bd ++ js) [] g) =
      ((runGuardsK c.r0 (b.params.length - n) n c.k a.kind).all fun (v, p, x) =>
          (Rs.getD (v - c.r0) []).getD ((bd ++ js).getD p 0) 0 == x) := by
    intro t
    apply all2_all _ hok.hG
    rintro g ⟨v, p, x⟩ hsp hf
    obtain ⟨i, hvi, hik⟩ := runGuardsK_mem hnk hsp
    simp only at hvi
    subst hvi
    obtain ⟨a', ha'⟩ : ∃ a', c.sp.steps[i]? = some a' :=
      ⟨_, List.getElem?_eq_getElem (by simp only [SCtx.k] at hik; omega)⟩
    obtain ⟨xv, -, hx, -, -, -, -, hd⟩ := c.var ha' hik
    rw [eval_runGuardK hl Rs hx hd hf]
    simp
  rw [List.mem_filter, effects_appK c.run hl Rs hA, hra, hstrip, List.mem_map,
    all_partition (·.readsFrom c.r0), hrg]
  constructor
  · rintro ⟨⟨t0, ht0, rfl⟩, hgd⟩
    have htl : t0.length = c.r0 := (length_effects ht0).trans hl
    simp only [Bool.and_eq_true] at hgd
    obtain ⟨hr, hgd⟩ := hgd
    exact ⟨hr, t0, List.mem_filter.mpr ⟨ht0, (hguard t0 htl) ▸ hgd⟩, rfl⟩
  · rintro ⟨hr, t0, ht0, rfl⟩
    obtain ⟨ht0e, ht0g⟩ := List.mem_filter.mp ht0
    have htl : t0.length = c.r0 := (length_effects ht0e).trans hl
    refine ⟨⟨t0, ht0e, rfl⟩, ?_⟩
    simp only [Bool.and_eq_true]
    exact ⟨hr, (hguard t0 htl).symm ▸ ht0g⟩

end Step

end RdraIsh.Deep
