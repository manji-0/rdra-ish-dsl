import RdraIsh.Deep.Local3Comp
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# One binding of a built two-entity action

docs/design/lean-deep-compile.md, "Core₃". Under one binding, a built two-entity action that
passes `twoBOk` steps as its parent's part (`mainB`) and then its child's part (`childB`) from
the parent's successor (`two_step`): the two groups of effects write apart (`effects_split`),
each part is the group with its params renamed (`effects_ren`, `eval_ren`), and each group's
guards read what the other group leaves alone (`eval_next_congr`, `eval_pre_congr`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

/-! ## A guard reads its vars alone -/

theorem operand_next_congr {S t t' : Built.State} {P B : List Nat} {x : Built.Term}
    (h : ∀ v ∈ x.nextVars, ∀ k, getV t v k = getV t' v k) :
    T.operand S t P B x = T.operand S t' P B x := by
  cases x with
  | slot v a =>
    cases a with
    | next p => simp only [TS.operand, h v (by simp [Built.Term.nextVars])]
    | _ => rfl
  | _ => rfl

theorem eval_next_congr {S t t' : Built.State} {P : List Nat} :
    ∀ (g : Built.Pred) (B : List Nat), (∀ v ∈ g.nextVars, ∀ k, getV t v k = getV t' v k) →
      T.eval S t P B g = T.eval S t' P B g
  | .tt, _, _ => by simp [TS.eval]
  | .ff, _, _ => by simp [TS.eval]
  | .cmp l op r, B, h => by
    simp only [TS.eval]
    rw [operand_next_congr fun v hv => h v (by simp [Built.Pred.nextVars, hv]),
      operand_next_congr fun v hv => h v (by simp [Built.Pred.nextVars, hv])]
  | .inn x ys, B, h => by
    simp only [TS.eval]
    rw [operand_next_congr fun v hv => h v (by simp [Built.Pred.nextVars, hv])]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_next_congr fun v hv => h v (by
      simp only [Built.Pred.nextVars, List.mem_append, List.mem_flatMap]
      exact Or.inr ⟨y, hy, hv⟩)]
  | .not p, B, h => by
    simp only [TS.eval]
    rw [eval_next_congr p B fun v hv => h v (by simpa [Built.Pred.nextVars] using hv)]
  | .and ps, B, h => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_next_congr p B fun v hv => h v (by
      simp only [Built.Pred.nextVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)
  | .or ps, B, h => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_next_congr p B fun v hv => h v (by
      simp only [Built.Pred.nextVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)
  | .all e p, B, h => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [eval_next_congr p (B ++ [k]) fun v hv => h v (by simpa [Built.Pred.nextVars] using hv)]
  | .any e p, B, h => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [eval_next_congr p (B ++ [k]) fun v hv => h v (by simpa [Built.Pred.nextVars] using hv)]
  | .count e p op n, B, h => by
    simp only [TS.eval]
    congr 3
    apply List.filter_congr
    intro k _
    rw [eval_next_congr p (B ++ [k]) fun v hv => h v (by simpa [Built.Pred.nextVars] using hv)]

theorem operand_pre_congr {S S' t : Built.State} {P B : List Nat} {x : Built.Term}
    (h : ∀ v ∈ x.slotVars, ∀ k, getV S v k = getV S' v k) :
    T.operand S t P B x = T.operand S' t P B x := by
  cases x with
  | slot v a =>
    cases a with
    | next p => rfl
    | _ => simp only [TS.operand, h v (by simp [Built.Term.slotVars])]
  | _ => rfl

theorem eval_pre_congr {S S' t : Built.State} {P : List Nat} :
    ∀ (g : Built.Pred) (B : List Nat), (∀ v ∈ g.slotVars, ∀ k, getV S v k = getV S' v k) →
      (∀ e ∈ g.quantEnts, ∀ k, T.present S e k = T.present S' e k) →
      T.eval S t P B g = T.eval S' t P B g
  | .tt, _, _, _ => by simp [TS.eval]
  | .ff, _, _, _ => by simp [TS.eval]
  | .cmp l op r, B, h, _ => by
    simp only [TS.eval]
    rw [operand_pre_congr fun v hv => h v (by simp [Built.Pred.slotVars, hv]),
      operand_pre_congr fun v hv => h v (by simp [Built.Pred.slotVars, hv])]
  | .inn x ys, B, h, _ => by
    simp only [TS.eval]
    rw [operand_pre_congr fun v hv => h v (by simp [Built.Pred.slotVars, hv])]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_pre_congr fun v hv => h v (by
      simp only [Built.Pred.slotVars, List.mem_append, List.mem_flatMap]
      exact Or.inr ⟨y, hy, hv⟩)]
  | .not p, B, h, hq => by
    simp only [TS.eval]
    rw [eval_pre_congr p B (fun v hv => h v (by simpa [Built.Pred.slotVars] using hv))
      fun e he => hq e (by simpa [Built.Pred.quantEnts] using he)]
  | .and ps, B, h, hq => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_pre_congr p B (fun v hv => h v (by
      simp only [Built.Pred.slotVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)) fun e he => hq e (by
      simp only [Built.Pred.quantEnts, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, he⟩)
  | .or ps, B, h, hq => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_pre_congr p B (fun v hv => h v (by
      simp only [Built.Pred.slotVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)) fun e he => hq e (by
      simp only [Built.Pred.quantEnts, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, he⟩)
  | .all e p, B, h, hq => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [hq e (by simp [Built.Pred.quantEnts]) k,
      eval_pre_congr p (B ++ [k]) (fun v hv => h v (by simpa [Built.Pred.slotVars] using hv))
        fun e' he' => hq e' (by simp [Built.Pred.quantEnts, he'])]
  | .any e p, B, h, hq => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [hq e (by simp [Built.Pred.quantEnts]) k,
      eval_pre_congr p (B ++ [k]) (fun v hv => h v (by simpa [Built.Pred.slotVars] using hv))
        fun e' he' => hq e' (by simp [Built.Pred.quantEnts, he'])]
  | .count e p op n, B, h, hq => by
    simp only [TS.eval]
    congr 3
    apply List.filter_congr
    intro k _
    rw [hq e (by simp [Built.Pred.quantEnts]) k,
      eval_pre_congr p (B ++ [k]) (fun v hv => h v (by simpa [Built.Pred.slotVars] using hv))
        fun e' he' => hq e' (by simp [Built.Pred.quantEnts, he'])]

/-! ## The frame of a group of effects -/

/-- A successor of effects that write no var `Q` holds of holds those vars as the pre-state. -/
theorem effects_frame {a : Action} {bd : List Nat} {S t : Built.State} {Q : Nat → Bool}
    (hd : ∀ x ∈ a.effects, isDelete x = false)
    (hw : ∀ x ∈ a.effects, ∀ w ∈ effW T a bd S x, Q w.1 = false)
    (hc : ∀ x ∈ a.effects, ∀ c ∈ effC S bd x, Q c.1 = false)
    (ht : t ∈ T.effects a bd S) {v : Nat} (hv : Q v = true) (k : Nat) :
    getV t v k = getV S v k := by
  rw [effects_canon S hd] at ht
  simp only [List.mem_map, mem_picks] at ht
  obtain ⟨pk, hpk, rfl⟩ := ht
  have h1 : ∀ e ∈ pk, e.1 ≠ v := fun e he hev => by
    obtain ⟨c, hc', hce⟩ := pickOf_vars hpk e he
    obtain ⟨c0, hc0, hcc⟩ := List.mem_map.mp hc'
    obtain ⟨x, hx, hcx⟩ := List.mem_flatMap.mp hc0
    have := hc x hx c0 hcx
    have h1 : c.1 = c0.1 := by rw [← hcc]
    rw [← h1, hce, hev, hv] at this
    cases this
  have h2 : ∀ e ∈ a.effects.flatMap (effW T a bd S), e.1 ≠ v := fun e he hev => by
    obtain ⟨x, hx, hex⟩ := List.mem_flatMap.mp he
    have := hw x hx e hex
    rw [hev, hv] at this
    cases this
  rw [getV_applyPick_ne pk _ h1, getV_applyPick_ne _ _ h2]

/-! ## One binding of a two-entity action -/

/-- What the step of a two-entity action under binding `bd` asks: the parent's param `pm` and
the child's `pc`; the effects split by their row, on disjoint vars (`q` the parent's); the
parent's guards read the successor on the parent's vars, the child's read the pre-state off
them; and each part's renaming binds its params where `bd` does. -/
structure TwoStep (M : Model) (T : TS) (a : Act) (b : Action) (bd : List Nat) (S : Built.State) (pm pc : Nat)
    (q : Nat → Bool) (cbd : List Nat) : Prop where
  split : SplitOk T b bd S (fun x => x.row? == some pm) q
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

theorem renMain_inj (pm : Nat) : ∀ p q, renMain pm p = renMain pm q → p = q := by
  intro p q h
  simp only [renMain] at h
  split at h <;> split at h <;> omega

theorem renChild_inj {pm pc : Nat} (hne : pm ≠ pc) :
    ∀ p q, renChild pm pc p = renChild pm pc q → p = q := by
  intro p q h
  simp only [renChild] at h
  split at h <;> split at h <;> (try split at h) <;> (try split at h) <;> omega

theorem present_congr {S S' : Built.State} {e : Nat}
    (h : ∀ en, T.ent? e = some en → ∀ k, getV S en.exists k = getV S' en.exists k) (k : Nat) :
    T.present S e k = T.present S' e k := by
  simp only [TS.present]
  cases hen : T.ent? e with
  | none => rfl
  | some en => simp only [h en hen k]

/-- Under one binding, a two-entity action steps as its parent's part, then its child's part
from the parent's successor. -/
theorem two_step {a : Act} {b : Action} {bd : List Nat} {S : Built.State} {pm pc : Nat}
    {q : Nat → Bool} {cbd : List Nat} (h : TwoStep M T a b bd S pm pc q cbd) (t : Built.State) :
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
    refine effects_frame (Q := fun v => !q v) (fun x hx => hsp.del x (List.mem_filter.mp hx).1)
      (fun x hx w hw => ?_) (fun x hx c hc => ?_) ht1 (by simp [hv]) k
    · have hx' := List.mem_filter.mp hx
      have := hsp.writes x hx'.1 w hw
      simp_all
    · have hx' := List.mem_filter.mp hx
      have := hsp.choices x hx'.1 c hc
      simp_all
  have hframeC : ∀ t1 t, t ∈ T.effects { b with effects := b.effects.filter fun x => !(x.row? == some pm) } bd t1 →
      (∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)), ∀ w ∈ effW T b bd t1 x, q w.1 = false) →
      (∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)), ∀ c ∈ effC t1 bd x, q c.1 = false) →
      ∀ v, q v = true → ∀ k, getV t v k = getV t1 v k := by
    intro t1 t ht hw hc v hv k
    exact effects_frame (Q := q) (fun x hx => hsp.del x (List.mem_filter.mp hx).1) hw hc ht hv k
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
    rw [hsp.writes x hx'.1 w hw]
    simpa using hx'.2
  have hcC : ∀ t1, (∀ v, q v = false → ∀ k, getV t1 v k = getV S v k) →
      ∀ x ∈ b.effects.filter (fun x => !(x.row? == some pm)), ∀ c ∈ effC t1 bd x,
        q c.1 = false := by
    intro t1 hA x hx c hc
    rw [effC_congr (hreads t1 hA x hx)] at hc
    have hx' := List.mem_filter.mp hx
    rw [hsp.choices x hx'.1 c hc]
    simpa using hx'.2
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
    obtain ⟨t1, ht1, ht2⟩ := (effects_split hsp t).mp hte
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
    refine List.mem_filter.mpr ⟨(effects_split hsp t).mpr ⟨t1, ht1e, ht2e⟩, ?_⟩
    rw [hsplitG, Bool.and_eq_true]
    exact ⟨(hGm t1 t hC) ▸ ht1g, (hGc t1 t hA) ▸ ht2g⟩

end RdraIsh.Deep
