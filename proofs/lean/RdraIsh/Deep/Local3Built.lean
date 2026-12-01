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

theorem twoStep_of (hents : entsOk T = true) {a : Act} {o : Other} {b : Action} {pm pc : Nat}
    (hao : a.other = some o) (htw : twoParams M T a.ent o.ent b = some (pm, pc))
    (hbok : twoBOk M T a b = true) (bd : List Nat) (S : Built.State) :
    TwoStep T a b bd S pm pc (fun v => varEntOf T v == some (b.params.getD pm ⟨0, .existing⟩).ent) := by
  obtain ⟨pb, cb, p0, p1, hpb, hcb, hne, hps, hcase⟩ := twoParams_spec htw
  have h := hbok
  simp only [twoBOk, hao, htw, Bool.and_eq_true] at h
  obtain ⟨-, hg, hx⟩ := h
  rw [List.all_eq_true] at hg hx
  have hpbe : (b.params.getD pm ⟨0, .existing⟩).ent = pb := by
    rcases hcase with ⟨rfl, rfl, h0, -⟩ | ⟨rfl, rfl, -, h1⟩ <;> simp [*]
  have hcbe : ∀ d, (b.params.getD pc d).ent = cb := by
    intro d
    rcases hcase with ⟨rfl, rfl, -, h1⟩ | ⟨rfl, rfl, h0, -⟩ <;> simp [*]
  have hpmc : pm ≠ pc := by rcases hcase with ⟨rfl, rfl, -⟩ | ⟨rfl, rfl, -⟩ <;> decide
  rw [hpbe]
  rw [hpbe] at hg hx
  have hdel : ∀ x ∈ b.effects, isDelete x = false := by
    intro x hxm
    have := hx x hxm
    cases x <;> simp [isDelete, Built.Eff.row?, Built.Eff.var?] at this ⊢
  have hcls : ∀ x ∈ b.effects, (x.row? = some pm ∧ (∀ v ∈ x.var?, varEntOf T v = some pb) ∧
        ∀ v p q, x ≠ .assign v p (.param q)) ∨
      (x.row? = some pc ∧ (∀ v ∈ x.var?, varEntOf T v ≠ some pb) ∧
        ∀ v p q, x = .assign v p (.param q) → q = pm) := by
    intro x hxm
    have := hx x hxm
    cases x with
    | assign v p rhs =>
      cases rhs with
      | lit => simpa [Built.Eff.row?, Built.Eff.var?] using this
      | param q =>
        simp [Built.Eff.row?, Built.Eff.var?] at this
        simp [Built.Eff.row?, Built.Eff.var?, this]
    | _ => simp [Built.Eff.row?, Built.Eff.var?] at this ⊢ <;> assumption
  have hpm' : (some pc == some pm) = false := by simpa using Ne.symm hpmc
  refine ⟨⟨hdel, ?_, ?_, ?_⟩, ?_, ?_, ?_, ?_, ?_, ?_, hpmc⟩
  · intro x hxm w hw
    rcases effW_var hw with ⟨v, hv, hwv⟩ | ⟨p, en, rfl, hen, hwe⟩
    · rcases hcls x hxm with ⟨hr, hm, -⟩ | ⟨hr, hm, -⟩
      · simp [hr, hwv, hm v hv]
      · simp [hr, hwv, hm v hv, hpm']
    · rcases hcls _ hxm with ⟨hr, -, -⟩ | ⟨hr, -, -⟩
      · simp only [Built.Eff.row?, Option.some.injEq] at hr
        subst hr
        rw [hpbe] at hen
        simp [hwe, varEntOf_exists hents hen, Built.Eff.row?]
      · simp only [Built.Eff.row?, Option.some.injEq] at hr
        subst hr
        rw [hcbe] at hen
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
    · refine ⟨fun p hp => ?_, fun p hp => ?_⟩
      · cases x with
        | assign v p' rhs =>
          cases rhs with
          | lit => simp_all [effBinds, Built.Eff.row?, renChild]
          | param q =>
            have := hq v p' q rfl
            simp only [Built.Eff.row?, Option.some.injEq] at hr
            simp only [effBinds, List.mem_cons, List.not_mem_nil, or_false] at hp
            rcases hp with rfl | rfl
            · simp [renChild, hr]
            · simp [renChild, this, hpmc]
        | tick => simp [effBinds] at hp
        | _ => simp_all [effBinds, Built.Eff.row?, renChild]
      · rw [hr] at hp
        simp only [Option.toList_some, List.mem_singleton] at hp
        subst hp
        simp only [childB, renChild, ↓reduceIte, List.getD_cons_zero]
        rw [hcbe, hcbe]
  · intro g hgm hall p hp
    have := (List.all_eq_true.mp hall) p hp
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
    simp [renChild]

end RdraIsh.Deep
