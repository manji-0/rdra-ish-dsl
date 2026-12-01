import RdraIsh.Deep.Local3Bind
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The built two-entity action the check splits

docs/design/lean-deep-compile.md, "Core₃". A built action that passes `twoBOk` steps under each
binding as its two parts (`twoStep_of`, for `two_step`): its effects on the parent's param write
the parent's vars and its others the child's, and each guard reads one part.
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

theorem twoParams_spec {pe ce : Nat} {b : Action} {pm pc : Nat}
    (h : twoParams M T pe ce b = some (pm, pc)) :
    ∃ pb cb p0 p1, bent M T pe = some pb ∧ bent M T ce = some cb ∧ pb ≠ cb ∧
      b.params = [p0, p1] ∧
      ((pm = 0 ∧ pc = 1 ∧ p0.ent = pb ∧ p1.ent = cb) ∨
        (pm = 1 ∧ pc = 0 ∧ p0.ent = cb ∧ p1.ent = pb)) := by
  unfold twoParams at h
  split at h
  · rename_i pb cb p0 p1 hpb hcb hps
    refine ⟨pb, cb, p0, p1, hpb, hcb, ?_, hps, ?_⟩
    · intro heq
      simp [heq] at h
    · split at h
      · cases h
      · split at h
        · rename_i _ hh
          simp only [Bool.and_eq_true, beq_iff_eq] at hh
          simp only [Option.some.injEq, Prod.mk.injEq] at h
          exact Or.inl ⟨h.1.symm, h.2.symm, hh⟩
        · split at h
          · rename_i _ _ hh
            simp only [Bool.and_eq_true, beq_iff_eq] at hh
            simp only [Option.some.injEq, Prod.mk.injEq] at h
            exact Or.inr ⟨h.1.symm, h.2.symm, hh⟩
          · cases h
  · cases h

theorem varEntOf_exists (h : entsOk T = true) {e : Nat} {en : Built.Ent} (hen : T.ent? e = some en) :
    varEntOf T en.exists = some e := by
  obtain ⟨⟨x, hx, hxk⟩, -⟩ := entsOk_spec h hen
  simp [varEntOf, hx, hxk]

theorem effW_var {b : Action} {bd : List Nat} {S : Built.State} {x : Built.Eff}
    {w : Nat × Nat × Nat} (hw : w ∈ effW T b bd S x) :
    (∃ v ∈ x.var?, w.1 = v) ∨ ∃ p en, x = .create p ∧
      T.ent? (b.params.getD p ⟨0, .existing⟩).ent = some en ∧ w.1 = en.exists := by
  cases x with
  | create p =>
    right
    simp only [effW] at hw
    split at hw
    · rename_i en hen
      simp only [List.mem_singleton] at hw
      exact ⟨p, en, rfl, hen, by rw [hw]⟩
    · simp at hw
  | assign v p rhs =>
    left
    simp only [effW, List.mem_singleton] at hw
    exact ⟨v, rfl, by rw [hw]⟩
  | trans v p arms =>
    left
    simp only [effW] at hw
    split at hw
    · simp only [List.mem_singleton] at hw
      exact ⟨v, rfl, by rw [hw]⟩
    · simp at hw
  | _ => simp [effW] at hw

theorem effC_var {bd : List Nat} {S : Built.State} {x : Built.Eff} {c : Nat × Nat × List Nat}
    (hc : c ∈ effC S bd x) : c.1 ∈ x.var? := by
  cases x with
  | trans v p arms =>
    simp only [effC] at hc
    split at hc <;> simp_all [Built.Eff.var?]
  | choose v p vs => simp_all [effC, Built.Eff.var?]
  | _ => simp [effC] at hc

theorem effReads_var {x : Built.Eff} {v : Nat} (hv : v ∈ effReads x) : v ∈ x.var? := by
  cases x <;> simp_all [effReads, Built.Eff.var?]

/-- Built action `b` of two-entity action `a` without its links, and without a move's assignment
and its unlink guards. -/
def restB (M : Model) (a : Act) (b : Action) (pm pc : Nat) : Action :=
  { b with guards := b.guards.filter (fun g => !linkG pm pc g && !isUnlink M a pc g),
           effects := b.effects.filter fun x => !isMove M a pm pc x }

/-- Without a move, only the links are left out. -/
theorem restB_eq {a : Act} (h : moves M a = false) (b : Action) (pm pc : Nat) :
    restB M a b pm pc = { b with guards := b.guards.filter fun g => !linkG pm pc g } := by
  simp only [restB, isUnlink, h, Bool.false_and, Bool.not_false, Bool.and_true]
  congr 1
  exact List.filter_eq_self.mpr fun x _ => by
    cases x with
    | assign v p rhs => cases rhs <;> simp [isMove, h]
    | _ => simp [isMove]

theorem isMove_row {a : Act} {pm pc : Nat} {x : Built.Eff} (h : isMove M a pm pc x = true) :
    ∃ v, x = .assign v pc (.param pm) ∧ moves M a = true := by
  cases x with
  | assign v p rhs =>
    cases rhs with
    | param q =>
      simp only [isMove, Bool.and_eq_true, beq_iff_eq] at h
      obtain ⟨⟨hm, rfl⟩, rfl⟩ := h
      exact ⟨v, rfl, hm⟩
    | lit => simp [isMove] at h
  | _ => simp [isMove] at h

theorem unlink_params {a : Act} {pc : Nat} {g : Pred} (h : isUnlink M a pc g = true) :
    g.params = [pc] := by
  simp only [isUnlink, Bool.and_eq_true, Option.isSome_iff_exists] at h
  obtain ⟨-, ov, hv⟩ := h
  unfold unlinkVar at hv
  split at hv
  · rename_i ov' p
    split at hv
    · rename_i hp
      subst hp
      simp [Built.Pred.params, Built.Term.params, Built.At.param?]
    · cases hv
  · cases hv

/-- The child's part's binding: the child's slot, and the parent's for a created child its key
binds (one that does not move). -/
def childBd (M : Model) (a : Act) (o : Other) (bd : List Nat) (pm pc : Nat) : List Nat :=
  if o.kind = .create ∧ moves M a = false then [bd.getD pc 0, bd.getD pm 0] else [bd.getD pc 0]

theorem childBd_head (M : Model) (a : Act) (o : Other) (bd : List Nat) (pm pc : Nat) :
    (childBd M a o bd pm pc).getD 0 0 = bd.getD pc 0 := by
  unfold childBd; split <;> rfl

theorem childBd_one {a : Act} {o : Other} (h : o.kind = .create) (hm : moves M a = false)
    (bd : List Nat) (pm pc : Nat) :
    (childBd M a o bd pm pc).getD 1 0 = bd.getD pm 0 := by
  simp [childBd, h, hm]

theorem linkG_params {a : Act} {pm pc : Nat} (hne : pm ≠ pc) {g : Pred} (h : linkG pm pc g = true) :
    mainG a pm g = false := by
  unfold linkG linkVar at h
  split at h
  · rename_i ov p q
    split at h
    · rename_i hpq
      obtain ⟨rfl, rfl⟩ := hpq
      simp [mainG, Built.Pred.params, Built.Term.params, Built.At.param?, Ne.symm hne]
    · simp at h
  · simp at h

theorem mainB_rest {a : Act} {b : Action} {pm pc : Nat} (hne : pm ≠ pc) :
    mainB a (restB M a b pm pc) pm = mainB a b pm := by
  simp only [mainB, restB, List.filter_filter]
  congr 2
  · apply List.filter_congr
    intro g _
    cases hl : linkG pm pc g
    · cases hu : isUnlink M a pc g
      · simp
      · simp [mainG, unlink_params hu, Ne.symm hne]
    · simp [linkG_params hne hl]
  · apply List.filter_congr
    intro x _
    cases hm : isMove M a pm pc x
    · simp
    · obtain ⟨v, rfl, -⟩ := isMove_row hm
      simp [Built.Eff.row?, Ne.symm hne]

theorem childB_rest {a : Act} {b : Action} {pm pc : Nat} :
    childB M a (restB M a b pm pc) pm pc = childB M a b pm pc := by
  simp only [childB, restB, List.filter_filter]
  congr 2
  · apply List.filter_congr
    intro g _
    cases linkG pm pc g <;> cases isUnlink M a pc g <;> simp
  · apply List.filter_congr
    intro x _
    cases isMove M a pm pc x <;> simp

theorem twoStep_of (hents : entsOk T = true) {a : Act} {o : Other} {b : Action} {pm pc : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) (hkd : a.kind ≠ .delete) (bd : List Nat) (S : Built.State) :
    TwoStep M T a (restB M a b pm pc) bd S pm pc
      (fun v => varEntOf T v == some (b.params.getD pm ⟨0, .existing⟩).ent) (childBd M a o bd pm pc) := by
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne, hps, hcase⟩ := twoParams_spec htw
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
  have hg' : ∀ g ∈ (restB M a b pm pc).guards, (if mainG a pm g = true then
      g.nextVars.all fun v => varEntOf T v == some pb
      else (g.params.all fun x => x == pc) && (g.slotVars.all fun x => !varEntOf T x == some pb) &&
        g.quantEnts.all fun x => x != pb) = true := by
    intro g hgm
    obtain ⟨hgm, hl⟩ := List.mem_filter.mp hgm
    have := hg g hgm
    simp only [Bool.and_eq_true, Bool.not_eq_true'] at hl
    replace hl := hl.1
    split at this
    · rw [if_pos (by assumption)]; exact this
    · rw [if_neg (by assumption)]
      simpa [hl] using this
  replace hg := hg'
  have hdel : ∀ x ∈ b.effects.filter (fun x => !isMove M a pm pc x), isDelete x = false := by
    intro x hxm
    have := hx x (List.mem_filter.mp hxm).1
    cases x <;> simp [isDelete, Built.Eff.row?, Built.Eff.var?] at this ⊢
  have hcls : ∀ x ∈ b.effects.filter (fun x => !isMove M a pm pc x), (x.row? = some pm ∧ (∀ v ∈ x.var?, varEntOf T v = some pb) ∧
        ∀ v p q, x ≠ .assign v p (.param q)) ∨
      (x.row? = some pc ∧ (∀ v ∈ x.var?, varEntOf T v ≠ some pb) ∧
        ∀ v p q, x = .assign v p (.param q) → q = pm ∧ o.kind = .create ∧ moves M a = false) := by
    intro x hxm
    have hnm := (List.mem_filter.mp hxm).2
    have := hx x (List.mem_filter.mp hxm).1
    cases x with
    | assign v p rhs =>
      cases rhs with
      | lit => simpa [Built.Eff.row?, Built.Eff.var?] using this
      | param q =>
        simp [Built.Eff.row?, Built.Eff.var?] at this
        obtain ⟨⟨rfl, rfl, hoc⟩, hv⟩ := this
        right
        refine ⟨rfl, by simpa [Built.Eff.var?] using hv, fun v' p' q' he => ?_⟩
        simp only [Built.Eff.assign.injEq, Built.Rhs.param.injEq] at he
        obtain ⟨-, -, rfl⟩ := he
        refine ⟨rfl, ?_⟩
        have hmf : moves M a = false := by simpa [isMove] using hnm
        rcases hoc with hoc | hm
        · exact ⟨hoc, hmf⟩
        · rw [hmf] at hm; cases hm
    | create p =>
      simp [Built.Eff.row?, Built.Eff.var?] at this
      rcases this with h1 | ⟨h1, -⟩ <;> simp [Built.Eff.row?, Built.Eff.var?, h1]
    | _ => simp [Built.Eff.row?, Built.Eff.var?] at this ⊢ <;> assumption
  have hpm' : (some pc == some pm) = false := by simpa using Ne.symm hpmc
  have hre : (restB M a b pm pc).effects = b.effects.filter fun x => !isMove M a pm pc x := rfl
  have hrp : (restB M a b pm pc).params = b.params := rfl
  refine ⟨⟨hdel, ?_, ?_, ?_⟩, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, hpmc⟩
  all_goals try simp only [hre, hrp]
  · intro x hxm w hw
    rcases effW_var hw with ⟨v, hv, hwv⟩ | ⟨p, en, rfl, hen, hwe⟩
    · rcases hcls x hxm with ⟨hr, hm, -⟩ | ⟨hr, hm, -⟩
      · simp [hr, hwv, hm v hv]
      · simp [hr, hwv, hm v hv, hpm']
    · rcases hcls _ hxm with ⟨hr, -, -⟩ | ⟨hr, -, -⟩
      · simp only [Built.Eff.row?, Option.some.injEq] at hr
        subst hr
        rw [hrp, hpbe] at hen
        simp [hwe, varEntOf_exists hents hen, Built.Eff.row?]
      · simp only [Built.Eff.row?, Option.some.injEq] at hr
        subst hr
        rw [hrp, hcbe] at hen
        simp [hwe, varEntOf_exists hents hen, Built.Eff.row?, Ne.symm hne, hpm']
  · intro x hxm c hc
    have hv := effC_var hc
    rcases hcls x hxm with ⟨hr, hm, -⟩ | ⟨hr, hm, -⟩
    · simp [hr, hm _ hv]
    · simp [hr, hm _ hv, hpm']
  · intro x hxm hP v hv
    have hv' := effReads_var hv
    rcases hcls x hxm with ⟨hr, -, -⟩ | ⟨-, hm, -⟩
    · simp [hr] at hP
    · simp [hm _ hv']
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
    rcases hcls x hxm with ⟨hr, -, ha⟩ | ⟨hr, -, -⟩
    · refine ⟨fun p hp => ?_, fun p hp => ?_⟩
      · cases x with
        | assign v p' rhs =>
          cases rhs with
          | lit => simp_all [effBinds, Built.Eff.row?, renMain]
          | param q => exact absurd rfl (ha v p' q)
        | tick => simp [effBinds] at hp
        | _ => simp_all [effBinds, Built.Eff.row?, renMain]
      · rw [hr] at hp
        simp only [Option.toList_some, List.mem_singleton] at hp
        subst hp
        simp [mainB, renMain]
    · exact absurd (hr.symm.trans hrow) (by simpa using Ne.symm hpmc)
  · intro x hxm hrow
    rcases hcls x hxm with ⟨hr, -, -⟩ | ⟨hr, -, hq⟩
    · exact absurd hr hrow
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
              exact childBd_one hcr.1 hcr.2 _ _ _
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
        simp only [childB, renChild, ↓reduceIte, List.getD_cons_zero, hrp]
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
    have := (List.mem_filter.mp hgm).2
    simp only [Bool.and_eq_true, Bool.not_eq_true'] at this
    exact this.1
  · intro x hxm
    simpa using (List.mem_filter.mp hxm).2
  · intro g hgm
    simp only [restB, List.mem_filter, Bool.and_eq_true, Bool.not_eq_true'] at hgm
    exact hgm.2.2

end RdraIsh.Deep
