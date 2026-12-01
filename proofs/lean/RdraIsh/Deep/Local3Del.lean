import RdraIsh.Deep.Local3Built
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The effects of an action that deletes one row and writes another

docs/design/lean-deep-compile.md, "Core₃". A built action whose effects split in a group that
only deletes the parent's row and a group that writes other vars without deleting: its
successors are the delete's, then the other group's from it (`effects_split_del`), since a
delete writes only the vars of its row's entity (`delStep_applyPick`, `getV_delStep_ne`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

/-! ## A delete commutes with writes of other vars -/

/-- The vars a delete of a row of built entity `en` writes. -/
def delVars (en : Built.Ent) : List Nat := en.exists :: en.columns

theorem foldl_setV_applyPick {k : Nat} {f : Nat → Nat} :
    ∀ (cols : List Nat) (L : List (Nat × Nat × Nat)) (t : Built.State),
      (∀ e ∈ L, e.1 ∉ cols) →
      cols.foldl (fun t v => setV t v k (f v)) (TS.applyPick t L) =
        TS.applyPick (cols.foldl (fun t v => setV t v k (f v)) t) L
  | [], _, _, _ => rfl
  | v :: cols, L, t, h => by
    simp only [List.foldl_cons]
    rw [← setV_applyPick L t fun e he hev => h e he (by rw [hev]; exact List.mem_cons_self ..)]
    exact foldl_setV_applyPick cols L _ fun e he hc => h e he (List.mem_cons_of_mem _ hc)

theorem getV_foldl_setV_ne {k j v : Nat} {f : Nat → Nat} :
    ∀ (cols : List Nat) (t : Built.State), v ∉ cols →
      getV (cols.foldl (fun t w => setV t w k (f w)) t) v j = getV t v j
  | [], _, _ => rfl
  | w :: cols, t, h => by
    simp only [List.foldl_cons]
    rw [getV_foldl_setV_ne cols _ fun hc => h (List.mem_cons_of_mem _ hc)]
    exact getV_setV_ne (Or.inl fun hw : w = v => h (hw ▸ List.mem_cons_self ..))

theorem delStep_applyPick {b : Action} {bd : List Nat} {p : Nat} {L : List (Nat × Nat × Nat)}
    (h : ∀ en, T.ent? (b.params.getD p ⟨0, .existing⟩).ent = some en → ∀ e ∈ L, e.1 ∉ delVars en)
    (t : Built.State) :
    T.delStep b bd (TS.applyPick t L) p = TS.applyPick (T.delStep b bd t p) L := by
  unfold TS.delStep
  split
  · rename_i en hen
    have h' := h en hen
    dsimp only
    rw [foldl_setV_applyPick _ L t fun e he hc => h' e he (List.mem_cons_of_mem _ hc),
      setV_applyPick L _ fun e he hev => h' e he (by rw [hev]; exact List.mem_cons_self ..)]
  · rfl

theorem getV_delStep_ne {b : Action} {bd : List Nat} {p v : Nat}
    (h : ∀ en, T.ent? (b.params.getD p ⟨0, .existing⟩).ent = some en → v ∉ delVars en)
    (t : Built.State) (k : Nat) : getV (T.delStep b bd t p) v k = getV t v k := by
  unfold TS.delStep
  split
  · rename_i en hen
    have h' := h en hen
    dsimp only
    rw [getV_setV_ne (Or.inl fun hv : en.exists = v => h' (hv ▸ List.mem_cons_self ..)),
      getV_foldl_setV_ne _ _ fun hc => h' (List.mem_cons_of_mem _ hc)]
  · rfl

/-! ## The effects with deletes -/

/-- The params an effect deletes. -/
def delP : Built.Eff → List Nat
  | .delete p => [p]
  | _ => []

theorem fold_all {a : Action} {b : List Nat} (s : Built.State) :
    ∀ (xs : List Built.Eff) (t : Built.State) (del : List Nat) (ch : List (Nat × Nat × List Nat)),
      xs.foldl (T.effStep a b s) (t, del, ch) =
        (TS.applyPick t (xs.flatMap (effW T a b s)), del ++ xs.flatMap delP,
          ch ++ xs.flatMap (effC s b))
  | [], t, del, ch => by simp [TS.applyPick]
  | x :: xs, t, del, ch => by
    simp only [List.foldl_cons, List.flatMap_cons, applyPick_append]
    cases x with
    | delete p =>
      simp only [TS.effStep, effW, effC, delP]
      rw [fold_all s xs]
      simp [TS.applyPick]
    | _ =>
      rw [effStep_canon s t del ch _ rfl, fold_all s xs]
      simp [delP]

theorem flatMap_filter_nil {α β : Type} (P : α → Bool) (f : α → List β) :
    ∀ (xs : List α), (∀ x ∈ xs, P x = true → f x = []) →
      xs.flatMap f = (xs.filter fun x => !P x).flatMap f
  | [], _ => rfl
  | x :: xs, h => by
    simp only [List.flatMap_cons, List.filter_cons]
    rw [flatMap_filter_nil P f xs fun y hy => h y (List.mem_cons_of_mem _ hy)]
    cases hp : P x
    · simp
    · simp [h x (List.mem_cons_self ..) hp]

/-- What splitting off the delete of the parent's row asks: the first group only deletes param
`pm`, whose entity's vars `q` holds of; the second does not delete, writes and chooses the
other vars on other params, and reads only those. -/
structure SplitDel (T : TS) (b : Action) (bd : List Nat) (S : Built.State) (P : Built.Eff → Bool)
    (q : Nat → Bool) (pm : Nat) : Prop where
  delA : ∀ x ∈ b.effects, P x = true → x = .delete pm
  delC : ∀ x ∈ b.effects, P x = false → isDelete x = false
  vars : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en → ∀ v ∈ delVars en, q v = true
  writes : ∀ x ∈ b.effects, P x = false → ∀ w ∈ effW T b bd S x, q w.1 = false
  choices : ∀ x ∈ b.effects, P x = false → ∀ c ∈ effC S bd x, q c.1 = false ∧ c.2.1 ≠ pm
  reads : ∀ x ∈ b.effects, P x = false → ∀ v ∈ effReads x, q v = false

/-- The deletes of param `pm`, applied. -/
def delAll (T : TS) (b : Action) (bd : List Nat) (n pm : Nat) (t : Built.State) : Built.State :=
  (List.replicate n pm).foldl (T.delStep b bd) t

theorem delAll_applyPick {b : Action} {bd : List Nat} {pm : Nat} {L : List (Nat × Nat × Nat)}
    (h : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en → ∀ e ∈ L, e.1 ∉ delVars en) :
    ∀ (n : Nat) (t : Built.State),
      delAll T b bd n pm (TS.applyPick t L) = TS.applyPick (delAll T b bd n pm t) L
  | 0, _ => rfl
  | n + 1, t => by
    simp only [delAll, List.replicate_succ, List.foldl_cons]
    rw [delStep_applyPick h]
    exact delAll_applyPick h n _

theorem getV_delAll_ne {b : Action} {bd : List Nat} {pm v : Nat}
    (h : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en → v ∉ delVars en)
    (k : Nat) : ∀ (n : Nat) (t : Built.State), getV (delAll T b bd n pm t) v k = getV t v k
  | 0, _ => rfl
  | n + 1, t => by
    simp only [delAll, List.replicate_succ, List.foldl_cons]
    rw [show (List.replicate n pm).foldl (T.delStep b bd) (T.delStep b bd t pm) =
      delAll T b bd n pm (T.delStep b bd t pm) from rfl, getV_delAll_ne h k n,
      getV_delStep_ne h]

theorem flatMap_delP {xs : List Built.Eff} {pm : Nat} (h : ∀ x ∈ xs, x = .delete pm) :
    xs.flatMap delP = List.replicate xs.length pm := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    rw [h x (List.mem_cons_self ..)]
    simp [delP, ih fun y hy => h y (List.mem_cons_of_mem _ hy), List.replicate_succ]

theorem effects_delA {b : Action} {bd : List Nat} {S : Built.State} {P : Built.Eff → Bool}
    {q : Nat → Bool} {pm : Nat} (h : SplitDel T b bd S P q pm) :
    T.effects { b with effects := b.effects.filter P } bd S =
      [delAll T b bd (b.effects.filter P).length pm S] := by
  have hdA : ∀ x ∈ b.effects.filter P, x = .delete pm := fun x hx =>
    h.delA x (List.mem_filter.mp hx).1 (List.mem_filter.mp hx).2
  simp only [TS.effects, fold_all]
  have hWA : (b.effects.filter P).flatMap (effW T { b with effects := b.effects.filter P } bd S)
      = [] := by
    rw [List.flatMap_eq_nil_iff]
    intro x hx
    rw [hdA x hx]; rfl
  have hCA : (b.effects.filter P).flatMap (effC S bd) = [] := by
    rw [List.flatMap_eq_nil_iff]
    intro x hx
    rw [hdA x hx]; rfl
  rw [hWA, hCA, flatMap_delP hdA]
  simp [TS.applyPick, TS.picks, delAll]
  rfl

/-- An action whose effects split in a delete of the parent's row and writes of other vars: its
successors are the delete's, then the writes' from it. -/
theorem effects_split_del {b : Action} {bd : List Nat} {S : Built.State} {P : Built.Eff → Bool}
    {q : Nat → Bool} {pm : Nat} (h : SplitDel T b bd S P q pm) (t : Built.State) :
    t ∈ T.effects b bd S ↔ ∃ t1 ∈ T.effects { b with effects := b.effects.filter P } bd S,
      t ∈ T.effects { b with effects := b.effects.filter fun x => !P x } bd t1 := by
  obtain ⟨n, hn⟩ : ∃ n, (b.effects.filter P).length = n := ⟨_, rfl⟩
  have hdA : ∀ x ∈ b.effects.filter P, x = .delete pm := fun x hx =>
    h.delA x (List.mem_filter.mp hx).1 (List.mem_filter.mp hx).2
  have hdC : ∀ x ∈ (b.effects.filter fun x => !P x), isDelete x = false := fun x hx =>
    h.delC x (List.mem_filter.mp hx).1 (by simpa using (List.mem_filter.mp hx).2)
  -- The deletes of the whole are the first group's.
  have hdels : b.effects.flatMap delP = List.replicate n pm := by
    rw [flatMap_filter_nil (fun x => !P x) delP b.effects fun x hx hp => by
      have := h.delC x hx (by simpa using hp)
      cases x <;> simp_all [isDelete, delP]]
    simp only [Bool.not_not]
    rw [flatMap_delP hdA, hn]
  have hW : b.effects.flatMap (effW T b bd S) =
      (b.effects.filter fun x => !P x).flatMap (effW T b bd S) :=
    flatMap_filter_nil P _ _ fun x hx hp => by rw [h.delA x hx hp]; rfl
  have hCh : b.effects.flatMap (effC S bd) =
      (b.effects.filter fun x => !P x).flatMap (effC S bd) :=
    flatMap_filter_nil P _ _ fun x hx hp => by rw [h.delA x hx hp]; rfl
  -- The second group's writes and choices avoid the delete's vars.
  have hWv : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en →
      ∀ e ∈ (b.effects.filter fun x => !P x).flatMap (effW T b bd S), e.1 ∉ delVars en := by
    intro en hen e he hv
    obtain ⟨x, hx, hex⟩ := List.mem_flatMap.mp he
    have h1 := h.writes x (List.mem_filter.mp hx).1 (by simpa using (List.mem_filter.mp hx).2) e hex
    rw [h.vars en hen _ hv] at h1
    cases h1
  -- The first group: the delete of the row.
  have hA : T.effects { b with effects := b.effects.filter P } bd S = [delAll T b bd n pm S] := by
    simp only [TS.effects, fold_all]
    have hWA : (b.effects.filter P).flatMap (effW T { b with effects := b.effects.filter P } bd S)
        = [] := by
      rw [List.flatMap_eq_nil_iff]
      intro x hx
      rw [hdA x hx]; rfl
    have hCA : (b.effects.filter P).flatMap (effC S bd) = [] := by
      rw [List.flatMap_eq_nil_iff]
      intro x hx
      rw [hdA x hx]; rfl
    rw [hWA, hCA, flatMap_delP hdA, hn]
    simp [TS.applyPick, TS.picks, delAll]
    rfl
  -- The second group, from the delete: it reads and writes as from `S`.
  have hkeep : ∀ x ∈ (b.effects.filter fun x => !P x), ∀ v ∈ effReads x, ∀ k,
      getV S v k = getV (delAll T b bd n pm S) v k := by
    intro x hx v hv k
    have hq := h.reads x (List.mem_filter.mp hx).1 (by simpa using (List.mem_filter.mp hx).2) v hv
    rw [getV_delAll_ne (fun en hen hvd => by rw [h.vars en hen v hvd] at hq; cases hq) k n S]
  have hC : T.effects { b with effects := b.effects.filter fun x => !P x } bd
      (delAll T b bd n pm S) =
        (TS.picks (((b.effects.filter fun x => !P x).flatMap (effC S bd)).map fun (v, p, vs) =>
          (v, bd.getD p 0, vs))).map (TS.applyPick (TS.applyPick (delAll T b bd n pm S)
            ((b.effects.filter fun x => !P x).flatMap (effW T b bd S)))) := by
    rw [effects_canon _ hdC]
    simp only [effW_with]
    rw [flatMap_congr_mem (g := effC S bd) fun x hx => (effC_congr (hkeep x hx)).symm,
      flatMap_congr_mem (g := effW T b bd S) fun x hx => (effW_congr (hkeep x hx)).symm]
  -- The whole.
  have hall : T.effects b bd S =
      (TS.picks (((b.effects.filter fun x => !P x).flatMap (effC S bd)).map fun (v, p, vs) =>
          (v, bd.getD p 0, vs))).map (TS.applyPick (TS.applyPick (delAll T b bd n pm S)
            ((b.effects.filter fun x => !P x).flatMap (effW T b bd S)))) := by
    simp only [TS.effects, fold_all, List.nil_append]
    rw [hdels, ← hW, ← hCh]
    have hfilt : ((b.effects.flatMap (effC S bd)).filter fun c =>
        !(List.replicate n pm).contains c.2.1) = b.effects.flatMap (effC S bd) := by
      rw [List.filter_eq_self]
      intro c hc
      obtain ⟨x, hx, hcx⟩ := List.mem_flatMap.mp hc
      have hP : P x = false := by
        cases hp : P x
        · rfl
        · rw [h.delA x hx hp] at hcx; cases hcx
      have hne := (h.choices x hx hP c hcx).2
      simp [List.mem_replicate, hne]
    rw [hfilt, hW]
    rw [show (List.replicate n pm).foldl (T.delStep b bd)
        (TS.applyPick S ((b.effects.filter fun x => !P x).flatMap (effW T b bd S))) =
        delAll T b bd n pm (TS.applyPick S _) from rfl, delAll_applyPick hWv]
  rw [hall, hA]
  simp only [List.mem_singleton, exists_eq_left, hC]

/-! ## One binding of a two-entity action that deletes its parent's row -/

structure TwoStepD (M : Model) (T : TS) (a : Act) (b : Action) (bd : List Nat) (S : Built.State) (pm pc : Nat)
    (q : Nat → Bool) (cbd : List Nat) : Prop where
  split : SplitDel T b bd S (fun x => x.row? == some pm) q pm
  mainGuards : ∀ g ∈ b.guards, mainG a pm g = true → ∀ v ∈ g.nextVars, q v = true
  childGuards : ∀ g ∈ b.guards, mainG a pm g = false →
    (∀ v ∈ g.slotVars, q v = false) ∧
      ∀ e ∈ g.quantEnts, ∀ en, T.ent? e = some en → q en.exists = false
  mainRen : ∀ x ∈ b.effects, x.row? = some pm →
    RenOk (renMain pm) b (mainB a b pm) bd [bd.getD pm 0] x
  childRen : ∀ x ∈ b.effects, x.row? ≠ some pm →
    RenOk (renChild pm pc) b (childB M a b pm pc) bd cbd x
  mainGRen : ∀ g ∈ b.guards, mainG a pm g = true →
    ∀ p ∈ g.params, [bd.getD pm 0].getD (renMain pm p) 0 = bd.getD p 0
  childGRen : ∀ g ∈ b.guards, mainG a pm g = false →
    ∀ p ∈ g.params, cbd.getD (renChild pm pc p) 0 = bd.getD p 0
  noLink : ∀ g ∈ b.guards, linkG pm pc g = false
  noMove : ∀ x ∈ b.effects, isMove M a pm pc x = false
  noUnlink : ∀ g ∈ b.guards, isUnlink M a pc g = false
  inj : pm ≠ pc

/-- Under one binding, a two-entity action that deletes its parent's row steps as the delete,
then its child's part from it. -/
theorem two_step_del {a : Act} {b : Action} {bd : List Nat} {S : Built.State} {pm pc : Nat}
    {q : Nat → Bool} {cbd : List Nat} (h : TwoStepD M T a b bd S pm pc q cbd) (t : Built.State) :
    t ∈ (T.effects b bd S).filter (fun t => b.guards.all fun g => T.eval S t bd [] g) ↔
      ∃ t1 ∈ (T.effects (mainB a b pm) [bd.getD pm 0] S).filter (fun t1 =>
          (mainB a b pm).guards.all fun g => T.eval S t1 [bd.getD pm 0] [] g),
        t ∈ (T.effects (childB M a b pm pc) cbd t1).filter (fun t =>
          (childB M a b pm pc).guards.all fun g => T.eval t1 t cbd [] g) := by
  have hsp := h.split
  -- Each part's effects are its group's, renamed.
  have hmain : ∀ S', T.effects (mainB a b pm) [bd.getD pm 0] S' =
      T.effects { b with effects := b.effects.filter fun x => x.row? == some pm } bd S' := by
    intro S'
    apply effects_ren (renMain_inj pm) S' rfl
    intro x hx
    have hx' := List.mem_filter.mp hx
    exact h.mainRen x hx'.1 (by simpa using hx'.2)
  have hchild : ∀ S', T.effects (childB M a b pm pc) cbd S' =
      T.effects { b with effects := b.effects.filter fun x => !(x.row? == some pm) } bd S' := by
    intro S'
    apply effects_ren (renChild_inj h.inj) S' (by
      simp only [childB]
      congr 1
      exact List.filter_congr fun x hx => by rw [h.noMove x hx]; simp [bne])
    intro x hx
    have hx' := List.mem_filter.mp hx
    exact h.childRen x hx'.1 (by simpa using hx'.2)
  -- What each group leaves alone.
  have hframeA : ∀ t1, t1 ∈ T.effects { b with effects := b.effects.filter fun x => x.row? == some pm } bd S →
      ∀ v, q v = false → ∀ k, getV t1 v k = getV S v k := by
    intro t1 ht1 v hv k
    rw [effects_delA hsp] at ht1
    rw [List.mem_singleton.mp ht1]
    exact getV_delAll_ne (fun en hen hvd => by rw [hsp.vars en hen v hvd] at hv; cases hv) k _ S
  have hframeC : ∀ t1 t, t ∈ T.effects { b with effects := b.effects.filter fun x => !(x.row? == some pm) } bd t1 →
      (∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)), ∀ w ∈ effW T b bd t1 x, q w.1 = false) →
      (∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)), ∀ c ∈ effC t1 bd x, q c.1 = false) →
      ∀ v, q v = true → ∀ k, getV t v k = getV t1 v k := by
    intro t1 t ht hw hc v hv k
    exact effects_frame (Q := q) (fun x hx => hsp.delC x (List.mem_filter.mp hx).1
      (by simpa using (List.mem_filter.mp hx).2)) hw hc ht hv k
  -- The child's group reads on a successor of the parent's as on `S`.
  have hreads : ∀ t1, (∀ v, q v = false → ∀ k, getV t1 v k = getV S v k) →
      ∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)),
        ∀ v ∈ effReads x, ∀ k, getV t1 v k = getV S v k := by
    intro t1 hA x hx v hv k
    have hx' := List.mem_filter.mp hx
    exact hA v (hsp.reads x hx'.1 (by simpa using hx'.2) v hv) k
  have hwC : ∀ t1, (∀ v, q v = false → ∀ k, getV t1 v k = getV S v k) →
      ∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)), ∀ w ∈ effW T b bd t1 x,
        q w.1 = false := by
    intro t1 hA x hx w hw
    rw [effW_congr (hreads t1 hA x hx)] at hw
    have hx' := List.mem_filter.mp hx
    exact hsp.writes x hx'.1 (by simpa using hx'.2) w hw
  have hcC : ∀ t1, (∀ v, q v = false → ∀ k, getV t1 v k = getV S v k) →
      ∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)), ∀ c ∈ effC t1 bd x,
        q c.1 = false := by
    intro t1 hA x hx c hc
    rw [effC_congr (hreads t1 hA x hx)] at hc
    have hx' := List.mem_filter.mp hx
    exact (hsp.choices x hx'.1 (by simpa using hx'.2) c hc).1
  -- The guards of each part, renamed, read as the action's own.
  have hGm : ∀ t1 t, (∀ v, q v = true → ∀ k, getV t v k = getV t1 v k) →
      ((mainB a b pm).guards.all fun g => T.eval S t1 [bd.getD pm 0] [] g) =
        ((b.guards.filter (mainG a pm)).all fun g => T.eval S t bd [] g) := by
    intro t1 t hC
    simp only [mainB, List.all_map, Function.comp_def]
    apply all_congr_mem'
    intro g hg
    have hg' := List.mem_filter.mp hg
    rw [eval_ren g [] (h.mainGRen g hg'.1 hg'.2),
      eval_next_congr g [] fun v hv k => (hC v (h.mainGuards g hg'.1 hg'.2 v hv) k).symm]
  have hGc : ∀ t1 t, (∀ v, q v = false → ∀ k, getV t1 v k = getV S v k) →
      ((childB M a b pm pc).guards.all fun g =>
          T.eval t1 t cbd [] g) =
        ((b.guards.filter fun g => !mainG a pm g).all fun g => T.eval S t bd [] g) := by
    intro t1 t hA
    simp only [childB, List.all_map, Function.comp_def]
    rw [List.filter_congr (q := fun g => !mainG a pm g) fun g hg => by
      rw [h.noLink g hg, h.noUnlink g hg]; simp]
    apply all_congr_mem'
    intro g hg
    have hg' := List.mem_filter.mp hg
    have hp : mainG a pm g = false := by simpa using hg'.2
    obtain ⟨hsv, hqe⟩ := h.childGuards g hg'.1 hp
    rw [eval_ren g [] (h.childGRen g hg'.1 hp),
      eval_pre_congr g [] (fun v hv k => hA v (hsv v hv) k) fun e he k =>
        present_congr (fun en hen k => hA _ (hqe e he en hen) k) k]
  have hsplitG : ∀ t, (b.guards.all fun g => T.eval S t bd [] g) =
      (((b.guards.filter (mainG a pm)).all fun g => T.eval S t bd [] g) &&
        ((b.guards.filter fun g => !mainG a pm g).all fun g => T.eval S t bd [] g)) :=
    fun t => all_partition _ _ _
  constructor
  · intro ht
    obtain ⟨hte, htg⟩ := List.mem_filter.mp ht
    obtain ⟨t1, ht1, ht2⟩ := (effects_split_del hsp t).mp hte
    have hA := hframeA t1 ht1
    have hC := hframeC t1 t ht2 (hwC t1 hA) (hcC t1 hA)
    rw [hsplitG, Bool.and_eq_true] at htg
    refine ⟨t1, List.mem_filter.mpr ⟨(hmain S).symm ▸ ht1, ?_⟩,
      List.mem_filter.mpr ⟨(hchild t1).symm ▸ ht2, ?_⟩⟩
    · rw [hGm t1 t hC]; exact htg.1
    · rw [hGc t1 t hA]; exact htg.2
  · rintro ⟨t1, ht1, ht2⟩
    obtain ⟨ht1e, ht1g⟩ := List.mem_filter.mp ht1
    obtain ⟨ht2e, ht2g⟩ := List.mem_filter.mp ht2
    rw [hmain] at ht1e
    rw [hchild] at ht2e
    have hA := hframeA t1 ht1e
    have hC := hframeC t1 t ht2e (hwC t1 hA) (hcC t1 hA)
    refine List.mem_filter.mpr ⟨(effects_split_del hsp t).mpr ⟨t1, ht1e, ht2e⟩, ?_⟩
    rw [hsplitG, Bool.and_eq_true]
    exact ⟨(hGm t1 t hC) ▸ ht1g, (hGc t1 t hA) ▸ ht2g⟩

/-! ## The built action that deletes its parent's row -/

theorem effC_row {S : Built.State} {bd : List Nat} {x : Built.Eff} {c : Nat × Nat × List Nat}
    (hc : c ∈ effC S bd x) : x.row? = some c.2.1 := by
  cases x with
  | trans v p arms =>
    simp only [effC] at hc
    split at hc <;> simp_all [Built.Eff.row?]
  | choose v p vs => simp_all [effC, Built.Eff.row?]
  | _ => simp [effC] at hc

variable {M : Model}

theorem twoStepD_of (hents : entsOk T = true) {a : Act} {o : Other} {b : Action} {pm pc : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) (hkd : a.kind = .delete) (hmv : moves M a = false)
    (bd : List Nat) (S : Built.State) :
    TwoStepD M T a (restB M a b pm pc) bd S pm pc
      (fun v => varEntOf T v == some (b.params.getD pm ⟨0, .existing⟩).ent) (childBd M a o bd pm pc) := by
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne, hps, hcase⟩ := twoParams_spec htw
  rw [restB_eq hmv]
  have h := hbok
  simp only [twoBOk, hao, htw, Bool.and_eq_true] at h
  obtain ⟨-, ⟨-, hg⟩, hx⟩ := h
  rw [List.all_eq_true] at hg hx
  simp only [hkd, ↓reduceIte] at hx
  have hpbe : (b.params.getD pm ⟨0, .existing⟩).ent = pb := by
    rcases hcase with ⟨rfl, rfl, h0, -⟩ | ⟨rfl, rfl, -, h1⟩ <;> simp [*]
  have hcbe : ∀ d, (b.params.getD pc d).ent = cb := by
    intro d
    rcases hcase with ⟨rfl, rfl, -, h1⟩ | ⟨rfl, rfl, h0, -⟩ <;> simp [*]
  have hpmc : pm ≠ pc := by rcases hcase with ⟨rfl, rfl, -⟩ | ⟨rfl, rfl, -⟩ <;> decide
  rw [hpbe]
  rw [hpbe] at hg hx
  -- The guards without the links.
  have hg' : ∀ g ∈ (b.guards.filter fun g => !linkG pm pc g), (if mainG a pm g = true then
      g.nextVars.all fun v => varEntOf T v == some pb
      else (g.params.all fun x => x == pc) && (g.slotVars.all fun x => !varEntOf T x == some pb) &&
        g.quantEnts.all fun x => x != pb) = true := by
    intro g hgm
    obtain ⟨hgm, hl⟩ := List.mem_filter.mp hgm
    have := hg g hgm
    simp only [Bool.not_eq_true'] at hl
    split at this
    · rw [if_pos (by assumption)]; exact this
    · rw [if_neg (by assumption)]
      simpa [hl] using this
  replace hg := hg'
  have hcls : ∀ x ∈ b.effects, (x = .delete pm) ∨
      (x.row? = some pc ∧ isDelete x = false ∧ (∀ v ∈ x.var?, varEntOf T v ≠ some pb) ∧
        ∀ v p q, x = .assign v p (.param q) → q = pm ∧ o.kind = .create) := by
    intro x hxm
    have := hx x hxm
    cases x with
    | assign v p rhs =>
      cases rhs with
      | lit => simpa [Built.Eff.row?, Built.Eff.var?, isDelete] using this
      | param q =>
        simp [Built.Eff.row?, Built.Eff.var?, hmv] at this
        simp [Built.Eff.row?, Built.Eff.var?, isDelete, this]
    | delete p =>
      simp [Built.Eff.row?, Built.Eff.var?] at this
      simp [this]
    | create p =>
      simp [Built.Eff.row?, Built.Eff.var?] at this
      simp [Built.Eff.row?, Built.Eff.var?, isDelete, this]
    | _ => simp [Built.Eff.row?, Built.Eff.var?, isDelete] at this ⊢ <;> assumption
  have hpm' : (some pc == some pm) = false := by simpa using Ne.symm hpmc
  refine ⟨⟨?_, ?_, ?_, ?_, ?_, ?_⟩, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, hpmc⟩
  all_goals try dsimp only
  · intro x hxm hP
    rcases hcls x hxm with h1 | ⟨hr, -, -⟩
    · exact h1
    · simp [hr, Ne.symm hpmc] at hP
  · intro x hxm hP
    rcases hcls x hxm with rfl | ⟨-, hd, -⟩
    · simp [Built.Eff.row?] at hP
    · exact hd
  · intro en hen v hv
    rw [hpbe] at hen
    simp only [delVars, List.mem_cons] at hv
    rcases hv with rfl | hv
    · simp [varEntOf_exists hents hen]
    · obtain ⟨-, hcols⟩ := entsOk_spec hents hen
      obtain ⟨x, hx, hk⟩ := hcols v hv
      rcases hk with hk | ⟨n, bb, hk⟩ <;> simp [varEntOf, hx, hk]
  · intro x hxm hP w hw
    rcases hcls x hxm with rfl | ⟨hr, -, hm, -⟩
    · simp [Built.Eff.row?] at hP
    · rcases effW_var hw with ⟨v, hv, hwv⟩ | ⟨p, en, rfl, hen, hwe⟩
      · simp [hwv, hm v hv]
      · simp only [Built.Eff.row?, Option.some.injEq] at hr
        subst hr
        rw [hcbe] at hen
        simp [hwe, varEntOf_exists hents hen, Ne.symm hne]
  · intro x hxm hP c hc
    rcases hcls x hxm with rfl | ⟨hr, -, hm, -⟩
    · simp [Built.Eff.row?] at hP
    · refine ⟨by simp [hm _ (effC_var hc)], fun hcp => ?_⟩
      have := effC_row hc
      rw [hr, hcp] at this
      exact hpmc (Option.some.inj this).symm
  · intro x hxm hP v hv
    rcases hcls x hxm with rfl | ⟨-, -, hm, -⟩
    · simp [effReads] at hv
    · simp [hm _ (effReads_var hv)]
  · intro g hgm hall v hv
    have := hg g hgm
    rw [if_pos hall] at this
    simpa using (List.all_eq_true.mp this) v hv
  · intro g hgm hall
    have := hg g hgm
    rw [if_neg (by simp [hall])] at this
    simp only [Bool.and_eq_true, List.all_eq_true] at this
    obtain ⟨⟨-, hsv⟩, hq⟩ := this
    refine ⟨fun v hv => by simpa using hsv v hv, fun e he en hen => ?_⟩
    rw [varEntOf_exists hents hen]
    simpa using hq e he
  · intro x hxm hrow
    rcases hcls x hxm with rfl | ⟨hr, -, -⟩
    · refine ⟨fun p hp => ?_, fun p hp => ?_⟩
      · simp only [effBinds, List.mem_singleton] at hp
        subst hp
        simp [renMain]
      · simp only [Built.Eff.row?, Option.toList_some, List.mem_singleton] at hp
        subst hp
        simp [mainB, renMain]
    · exact absurd (hr.symm.trans hrow) (by simpa using Ne.symm hpmc)
  · intro x hxm hrow
    rcases hcls x hxm with hr | ⟨hr, -, -, hq⟩
    · subst hr; simp [Built.Eff.row?] at hrow
    · simp only [Built.Eff.row?] at hr
      refine ⟨fun p hp => ?_, fun p hp => ?_⟩
      · cases x with
        | assign v p' rhs =>
          simp only [Option.some.injEq] at hr
          subst hr
          cases rhs with
          | lit =>
            simp only [effBinds, List.mem_singleton] at hp
            subst hp
            simp only [renChild, ↓reduceIte]; exact childBd_head _ _ _ _ _ _
          | param q =>
            obtain ⟨rfl, hcr⟩ := hq v p' q rfl
            simp only [effBinds, List.mem_cons, List.not_mem_nil, or_false] at hp
            rcases hp with rfl | rfl
            · simp only [renChild, ↓reduceIte]; exact childBd_head _ _ _ _ _ _
            · simp only [renChild, if_neg hpmc, ↓reduceIte]
              exact childBd_one hcr hmv _ _ _
        | tick => simp at hr
        | _ =>
          simp only [Option.some.injEq] at hr
          subst hr
          simp only [effBinds, List.mem_singleton] at hp
          subst hp
          simp only [renChild, ↓reduceIte]; exact childBd_head _ _ _ _ _ _
      · have hp' : p = pc := by
          cases x <;> simp only [Built.Eff.row?, Option.some.injEq, reduceCtorEq,
            Option.toList_some, List.mem_singleton] at hr hp <;> exact hp.trans hr
        subst hp'
        simp only [childB, renChild, ↓reduceIte, List.getD_cons_zero]
        rw [hcbe, hcbe]
  · intro g hgm hall p hp
    simp only [mainG, Bool.and_eq_true] at hall
    have := (List.all_eq_true.mp hall.1) p hp
    simp only [beq_iff_eq] at this
    subst this
    simp [renMain]
  · intro g hgm hall p hp
    have := hg g hgm
    rw [if_neg (by simp [hall])] at this
    simp only [Bool.and_eq_true, List.all_eq_true] at this
    have hp' := this.1.1 p hp
    simp only [beq_iff_eq] at hp'
    subst hp'
    simp only [renChild, ↓reduceIte]; exact childBd_head _ _ _ _ _ _
  · intro g hgm
    simpa using (List.mem_filter.mp hgm).2
  · intro x _
    cases x with
    | assign v p rhs => cases rhs <;> simp [isMove, hmv]
    | _ => simp [isMove]
  · intro g _
    simp [isUnlink, hmv]

end RdraIsh.Deep
