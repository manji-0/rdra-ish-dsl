import RdraIsh.Deep.Local1Init
import RdraIsh.Deep.Local2
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₂ₐ` is sound

docs/design/lean-deep-compile.md, "Core₂". A model of `Core₂ₐ` with its parent reads left out
(`M2`) and its built system with the parent-read guards left out (`T2`) pass the check of
`Core₁` (`check1_of_check2`), whose proof gives their steps. A parent read and its built guard
read only the pre-state, and read it alike (`parent_read_eval`); so the steps of `M` and `T` are
those of `M2` and `T2` where the parent reads hold.
-/

namespace RdraIsh.Deep

/-- The model with its actions' parent reads left out. -/
def M2 (M : Model) : Model := { M with acts := M.acts.map paramAct }

/-- A built action with its parent-read guards left out. -/
def dropPR (b : Action) : Action :=
  { b with guards := b.guards.filter fun g => (isParentRead g).isNone }

/-- The built system with its parent-read guards left out. -/
def T2 (T : TS) : TS := { T with acts := T.acts.map dropPR }

variable {M : Model} {T : TS} {β : Bounds}

theorem actOk_M2 (m : Nat) (a : Act) (b : Action) :
    actOk (M2 M) T m a b = actOk M T m a b := rfl

theorem keyOk_M2 (a : Act) (e : Ent) (bi : Nat) (b : Action) :
    keyOk (M2 M) T a e bi b = keyOk M T a e bi b := rfl

theorem enc1_M2 (s : State) : enc1 (M2 M) T s = enc1 M T s := rfl

theorem Inv1_M2 (m : Nat) (s : State) : Inv1 (M2 M) T m s = Inv1 M T m s := rfl

theorem varsOk1_M2 : varsOk1 (M2 M) T = varsOk1 M T := rfl

/-! ## `M2` and `dropPR` pass `Core₁`'s check, as far as the step lemmas read it -/

theorem created_M2 : (M2 M).created = M.created := by
  funext i
  simp [Model.created, Model.allActs, M2, List.any_map, Function.comp_def, Act.writesAs, paramAct]

theorem ownerStartOk_M2 : ownerStartOk (M2 M) T = ownerStartOk M T := by
  funext i bi k
  simp only [ownerStartOk, created_M2]
  rfl

theorem initOk1_M2 : initOk1 (M2 M) T β = initOk1 M T β := by
  simp only [initOk1, ownerStartOk_M2, created_M2]
  rfl

theorem filterMap_isD9_dropPR (b : Action) :
    (dropPR b).guards.filterMap isD9 = b.guards.filterMap isD9 := by
  simp only [dropPR]
  induction b.guards with
  | nil => rfl
  | cons g gs ih =>
    simp only [List.filter_cons]
    split
    · simp [List.filterMap_cons, ih]
    · rename_i h
      have : isD9 g = none := by
        cases hp : isParentRead g with
        | none => simp [hp] at h
        | some x =>
          unfold isParentRead at hp
          split at hp <;> first | (simp [isD9]; done) | cases hp
      simp [List.filterMap_cons, this, ih]

theorem keyOk_dropPR (a : Act) (e : Ent) (bi : Nat) (b : Action) :
    keyOk M T a e bi (dropPR b) = keyOk M T a e bi b := by
  simp only [keyOk, filterMap_isD9_dropPR]
  rfl

theorem strip_dropPR (b : Action) : strip T (dropPR b) = strip2 T b := by
  simp only [strip, strip2, dropPR, List.filter_filter]
  congr 2
  funext g
  exact Bool.and_comm _ _

/-- What `Core₂ₐ`'s check gives `Core₁`'s step lemmas, for the model without parent reads. -/
theorem core1_M2 (h : M.core2a = true) : (M2 M).core1 = true := by
  simp only [Model.core2a, Bool.and_eq_true, List.all_eq_true] at h
  obtain ⟨⟨⟨⟨hs, hv⟩, hk⟩, hp⟩, ha⟩ := h
  simp only [Model.core1, M2, Bool.and_eq_true, List.all_eq_true, List.mem_map]
  refine ⟨⟨⟨⟨hs, hv⟩, hk⟩, hp⟩, ?_⟩
  rintro _ ⟨a, ham, rfl⟩
  obtain ⟨⟨ho, hg⟩, hw⟩ := ha a ham
  refine ⟨⟨ho, fun r hr => ?_⟩, hw⟩
  simp only [paramAct, List.mem_filter, beq_iff_eq] at hr
  have := hg r hr.1
  simp only [Bool.and_eq_true, List.isEmpty_iff, Bool.or_eq_true, beq_iff_eq] at this
  simp [hr.2, this.1]

theorem keyOk_paramAct (a : Act) (e : Ent) (bi : Nat) (b : Action) :
    keyOk M T (paramAct a) e bi b = keyOk M T a e bi b := rfl

/-- What `Core₂ₐ`'s check gives `Core₁`'s step lemmas, for the model without parent reads. -/
theorem base_of_check2 (h : check2 M T β = true) : Base1 (M2 M) T β := by
  simp only [check2, Bool.and_eq_true, Bool.not_eq_true', List.all_eq_true, List.any_eq_true,
    beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨⟨hc, -⟩, hn⟩, hmn⟩, he⟩, hi⟩, hv⟩, -⟩, -⟩, hcn⟩, hacts⟩ := h
  have hn' := hn
  simp only [namesOk1, Bool.and_eq_true] at hn'
  have hn'' := hn'.1
  simp only [namesOk, Bool.and_eq_true] at hn''
  have he' := he
  simp only [entsOk1, Bool.and_eq_true] at he'
  refine ⟨Core1.of (core1_M2 hc), hn'.1, hn'.2, hn''.1.1.1, hmn, he'.1, he, by rw [varsOk1_M2]; exact hv,
    hcn, fun a' ha' => ?_, by rw [initOk1_M2]; exact hi⟩
  simp only [M2, List.mem_map] at ha'
  obtain ⟨a, ha, rfl⟩ := ha'
  have := hacts a ha
  split at this
  · rename_i b _
    refine ⟨dropPR b, ?_⟩
    unfold actOk2 at this
    unfold actOk1
    show (match (M2 M).ents[a.ent]?, bent (M2 M) T a.ent with
      | some e, some bi => keyOk (M2 M) T (paramAct a) e bi (dropPR b) &&
          actOk (M2 M) T β.intMax (paramAct a) (strip T (dropPR b))
      | _, _ => false) = true
    simp only [keyOk_M2, keyOk_paramAct, keyOk_dropPR, actOk_M2, strip_dropPR]
    show (match M.ents[a.ent]?, bent M T a.ent with
      | some e, some bi => keyOk M T a e bi b && actOk M T β.intMax (paramAct a) (strip2 T b)
      | _, _ => false) = true
    cases he : M.ents[a.ent]? with
    | none => simp [he] at this
    | some e =>
      cases hb : bent M T a.ent with
      | none => simp [he, hb] at this
      | some bi =>
        simp only [he, hb, Bool.and_eq_true] at this ⊢
        exact ⟨this.1.1, this.2⟩
  · cases this

/-! ## A parent read reads the parent's row alike on both sides -/

theorem operand_bound {e : Nat} {x : Built.Term} (hx : Built.Term.boundLocal T e x)
    {s t s' t' : Built.State} {P P' : List Nat} {j j' : Nat}
    (hs : ∀ v, OfEnt T e v → getV s v j = getV s' v j') :
    T.operand s t P [j] x = T.operand s' t' P' [j'] x := by
  match x, hx with
  | .slot v (.bound 0), hx =>
    simp only [Built.Term.boundLocal] at hx
    have hv : OfEnt T e v := by
      cases hvar : T.var? v with
      | none => simp [hvar] at hx
      | some y =>
        rw [hvar] at hx
        refine ⟨y, hvar, ?_⟩
        cases hk : y.kind <;> simp_all
    simp [TS.operand, TS.slotAt, hs v hv]
  | .lit _, _ => rfl
  | .int _, _ => rfl

theorem eval_bound {e : Nat} {s t s' t' : Built.State} {P P' : List Nat} {j j' : Nat}
    (hs : ∀ v, OfEnt T e v → getV s v j = getV s' v j') :
    ∀ (p : Built.Pred), Built.Pred.boundLocal T e p →
      T.eval s t P [j] p = T.eval s' t' P' [j'] p
  | .tt, _ => by simp [TS.eval]
  | .ff, _ => by simp [TS.eval]
  | .cmp l op r, h => by
    simp only [Built.Pred.boundLocal, Bool.and_eq_true] at h
    simp only [TS.eval]
    rw [operand_bound (t := t) (t' := t') (P := P) (P' := P') h.1 hs,
      operand_bound (t := t) (t' := t') (P := P) (P' := P') h.2 hs]
  | .inn x ys, h => by
    simp only [Built.Pred.boundLocal, Bool.and_eq_true, List.all_eq_true] at h
    simp only [TS.eval]
    rw [operand_bound (t := t) (t' := t') (P := P) (P' := P') h.1 hs]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_bound (t := t) (t' := t') (P := P) (P' := P') (h.2 y hy) hs]
  | .not p, h => by
    simp only [Built.Pred.boundLocal] at h
    simp only [TS.eval]
    rw [eval_bound (t := t) (t' := t') (P := P) (P' := P') hs p h]
  | .and ps, h => by
    simp only [Built.Pred.boundLocal, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_bound (t := t) (t' := t') (P := P) (P' := P') hs p (h ⟨p, hp⟩ (List.mem_attach _ _))
  | .or ps, h => by
    simp only [Built.Pred.boundLocal, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_bound (t := t) (t' := t') (P := P) (P' := P') hs p (h ⟨p, hp⟩ (List.mem_attach _ _))
  | .all _ _, h => by simp [Built.Pred.boundLocal] at h
  | .any _ _, h => by simp [Built.Pred.boundLocal] at h
  | .count _ _ _ _, h => by simp [Built.Pred.boundLocal] at h

theorem isParentRead_some {g : Built.Pred} {pb ov : Nat} {rest : List Built.Pred}
    (h : isParentRead g = some (pb, ov, rest)) :
    g = .any pb (.and (.cmp (.slot ov (.param 0)) .eq (.index (.bound 0)) :: rest)) := by
  unfold isParentRead at h
  split at h
  · cases h; rfl
  · cases h

end RdraIsh.Deep
