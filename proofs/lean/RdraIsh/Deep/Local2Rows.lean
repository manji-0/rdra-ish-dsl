import RdraIsh.Deep.Local1Init
import RdraIsh.Deep.Local2
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# One row of another entity, read alike by `Core₂ₐ`'s model and built system

docs/design/lean-deep-compile.md, "Core₂". The model of `Core₂ₐ` without its reads of other
rows (`M2`) and its built actions without their guards on other rows (`dropPR`) pass what
`Core₁`'s step lemmas read of the check (`base_of_check2`). Each read of another row and the
built guard the check paired with it read the pre-state alike (`parent_read_eval`,
`create_parent_eval`, `child_read_eval`, `free_read_eval`), from one row of the other entity
(`owner_cmp`, `present_enc1`, `rest_iff`).
-/

namespace RdraIsh.Deep

/-- The model with its actions' reads of other rows left out. -/
def M2 (M : Model) : Model := { M with acts := M.acts.map paramAct }

/-- A built action with its guards that read other rows left out, and the quantifiers of the
rest. -/
def dropPR (b : Action) : Action :=
  { b with guards := (b.guards.filter fun g => !isOtherRead g).map Built.Pred.split1 }

/-- The parents a create binds, one per mandatory key, in key order. -/
def parentChoices (e : Ent) (s : State) : List (List Nat) :=
  cartesian ((e.keys.filter (!·.optional)).map fun key => s.presentSlots key.parent)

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

/-- A guard on another row is no D9 guard. -/
theorem isD9_other {g : Built.Pred} (h : isOtherRead g = true) : isD9 g = none := by
  cases hd : isD9 g with
  | none => rfl
  | some x =>
    unfold isD9 at hd
    split at hd
    · simp [isOtherRead, isParentRead, isChildRead, isFreeRead, Built.Pred.readsParam1] at h
    · cases hd

theorem isD9_split1 (g : Built.Pred) : isD9 (Built.Pred.split1 g) = isD9 g := by
  cases g <;> simp [Built.Pred.split1, isD9]

theorem filterMap_isD9_dropPR (b : Action) :
    (dropPR b).guards.filterMap isD9 = b.guards.filterMap isD9 := by
  simp only [dropPR, List.filterMap_map, Function.comp_def, isD9_split1]
  induction b.guards with
  | nil => rfl
  | cons g gs ih =>
    simp only [List.filter_cons]
    split
    · simp [List.filterMap_cons, ih]
    · rename_i h
      have : isD9 g = none := isD9_other (by simpa using h)
      simp [this, ih]

theorem keyOk_dropPR (a : Act) (e : Ent) (bi : Nat) (b : Action) :
    keyOk M T a e bi (dropPR b) = keyOk M T a e bi b := by
  simp only [keyOk, filterMap_isD9_dropPR]
  rfl

theorem strip_dropPR (b : Action) : strip T (dropPR b) = strip2 T b := by
  simp only [strip, strip2, dropPR, List.filter_map, Function.comp_def, isD9_split1,
    List.filter_filter]
  congr 3
  funext g
  exact Bool.and_comm _ _

/-- What `Core₂ₐ`'s check gives `Core₁`'s step lemmas, for the model without reads of other
rows. -/
theorem core1_M2 (h : M.core2a = true) : (M2 M).core1 = true := by
  simp only [Model.core2a, Bool.and_eq_true, List.all_eq_true] at h
  obtain ⟨⟨⟨⟨hs, hv⟩, hk⟩, hp⟩, ha⟩ := h
  simp only [Model.core1, M2, Bool.and_eq_true, List.all_eq_true, List.mem_map]
  refine ⟨⟨⟨⟨hs, hv⟩, hk⟩, hp⟩, ?_⟩
  rintro _ ⟨a, ham, rfl⟩
  obtain ⟨⟨ho, hg⟩, hw⟩ := ha a ham
  refine ⟨⟨ho, fun r hr => ?_⟩, hw⟩
  simp only [paramAct, List.mem_map, List.mem_filter, beq_iff_eq] at hr
  obtain ⟨r0, ⟨-, hp0⟩, rfl⟩ := hr
  simp [hp0]

theorem keyOk_paramAct (a : Act) (e : Ent) (bi : Nat) (b : Action) :
    keyOk M T (paramAct a) e bi b = keyOk M T a e bi b := rfl

/-- What `Core₂ₐ`'s check gives `Core₁`'s step lemmas, for the model without reads of other
rows. -/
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
        exact ⟨this.1.1.1.1.1.1, this.2⟩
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

theorem any_range_iff {n : Nat} {f : Nat → Bool} :
    (List.range n).any f = true ↔ ∃ j, j < n ∧ f j = true := by
  simp [List.any_eq_true, List.mem_range]

/-- A slot of a model entity is present in `enc1 s` iff its row is. -/
theorem present_enc1 (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s) {i bi : Nat}
    {ei : Ent} {en : Built.Ent} (hei : M.ents[i]? = some ei) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {j : Nat} (hj : j < en.slots) :
    T.present (enc1 M T s) bi j = ((s.row i j).ex == .present) := by
  have hmp : ment M T bi = some i := ment_of_bent hc.mnames hb
  obtain ⟨-, hplen, hprows⟩ := hI bi en i ei hen hmp hei
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  have hjl : j < (s.rows i).length := hplen ▸ hj
  simp only [TS.present, hen]
  rw [getV_enc1_row ⟨xe, hxe, Or.inl ⟨bi, hxk⟩⟩, getV_enc_exists hen hmp hei hxe hxk hj
    (hprows _ (row_mem hjl)).2.2.2.1, encEx_one]

/-- The body of a read of another row, as the check paired it with a built guard's `rest`: the
two agree on a present row. -/
theorem rest_iff (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s) {i bi : Nat}
    {ei : Ent} {en : Built.Ent} (hei : M.ents[i]? = some ei) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {rest : List Built.Pred} {rd : Read}
    (hloc : rest.all (Built.Pred.boundLocal T bi) = true)
    (hvals : (rowVals T β.intMax bi ei).all (fun vals =>
        let x : Row := { ex := .present, vals }
        match encRow T bi ei x with
        | none => false
        | some (ex, xs) =>
          let S := oneRow T bi en ex xs
          (rest.all fun p => T.eval S S [] [0] p) == rd.body.eval x) = true)
    (t : Built.State) (bd : List Nat) {j : Nat} (hj : j < en.slots)
    (hjp : (s.row i j).ex = .present) :
    (∀ g ∈ rest, T.eval (enc1 M T s) t bd [j] g = true) ↔ rd.body.eval (s.row i j) = true := by
  have hmp : ment M T bi = some i := ment_of_bent hc.mnames hb
  obtain ⟨-, hplen, hprows⟩ := hI bi en i ei hen hmp hei
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  have hjl : j < (s.rows i).length := hplen ▸ hj
  obtain ⟨-, -, -, hs, hpv, -, -⟩ := hprows _ (row_mem hjl)
  have hv := List.all_eq_true.mp hvals _ (hpv hjp)
  obtain ⟨⟨ex, xs⟩, hy⟩ := Option.isSome_iff_exists.mp hs
  have hy' : encRow T bi ei { ex := .present, vals := (s.row i j).vals } = some (ex, xs) := by
    rw [← hy]; exact encRow_ev hjp.symm rfl
  simp only [hy', beq_iff_eq] at hv
  have hag := enc_agree_oneRow (M := M) (s := s) hen ⟨xe, hxe, Or.inl hxk⟩ hj
    (by rw [hmp]; simp only [Option.bind_some, hei]; exact hy)
  have hloc' := List.all_eq_true.mp hloc
  have heq : ∀ g ∈ rest, T.eval (enc1 M T s) t bd [j] g =
      T.eval (oneRow T bi en ex xs) (oneRow T bi en ex xs) [] [0] g := by
    intro g hg
    exact eval_bound (fun v hv' => (getV_enc1_row (rowVar_of_ofEnt hv') j).trans (hag v hv'))
      g (hloc' g hg)
  rw [Expr.eval_vals (x := s.row i j) (y := { ex := .present, vals := (s.row i j).vals }) rfl rd.body,
    ← hv]
  simp only [List.all_eq_true]
  exact ⟨fun h g hg => (heq g hg) ▸ h g hg, fun h g hg => (heq g hg).symm ▸ h g hg⟩

/-- The owner of slot `j` of model entity `i` on key `ki` (parent built `pb`), as owner var `ov`
of `enc1 s` holds it, compared with slot `q`. -/
theorem owner_cmp (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s) {i bi : Nat}
    {ei : Ent} {en : Built.Ent} (hei : M.ents[i]? = some ei) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {ki : Nat} {key : Key} (hkey : ei.keys[ki]? = some key) {pb ov : Nat}
    (hpb : bent M T key.parent = some pb) (hov : ownerVar T bi pb = some ov) {j : Nat}
    (hj : j < en.slots) :
    ∃ x, T.var? ov = some x ∧ x.dom = .inst pb key.optional ∧ ∀ q,
      ((Dom.inst pb key.optional).slotOf (getV (enc1 M T s) ov j) == some q) =
        ((s.row i j).owners.getD ki none == some q) := by
  have hm : ment M T bi = some i := ment_of_bent hc.mnames hb
  obtain ⟨-, hlen, hrows⟩ := hI bi en i ei hen hm hei
  have hjl : j < (s.rows i).length := hlen ▸ hj
  obtain ⟨-, hol, hmand, -, -, -, -⟩ := hrows _ (row_mem hjl)
  have hinit : initOk1 M T β = true := by rw [← initOk1_M2]; exact hc.init
  obtain ⟨pb'', ov'', x, hpb'', hov'', hx, hdom⟩ :=
    initOk1_key hinit hei hb hen (List.mem_of_getElem? hkey)
  rw [hpb] at hpb''; cases hpb''
  rw [hov] at hov''; cases hov''
  obtain ⟨y, hy, hyk⟩ := ownerVar_spec hov
  rw [hx] at hy; cases hy
  have hki : keyIdx M T ei pb = some ki :=
    keyIdx_of (M := M2 M) (T := T) hc.core hc.mnames (List.mem_of_getElem? hei) hkey hpb
  have hkk : ki < ei.keys.length := (List.getElem?_eq_some_iff.mp hkey).1
  have hgetD : (s.row i j).owners.getD ki key.base = (s.row i j).owners.getD ki none := by
    simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (hol ▸ hkk)]
  refine ⟨x, hx, hdom, fun q => ?_⟩
  rw [getV_enc1_owner hx hyk hen hj]
  simp only [ownerAt, hm, hei, hki, hkey, Option.bind_some, Option.map_some, Option.getD_some, hgetD]
  exact slotOf_encOwner (fun hopt => hgetD ▸ hmand ki key hkey hopt) pb q

/-- A parent read and the built guard the check paired with it read alike on `enc1 s`: the
row's owner is a present parent slot whose row satisfies the read's body. -/
theorem parent_read_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {a : Act} {e : Ent} {bi : Nat} {en : Built.Ent} (he : M.ents[a.ent]? = some e)
    (hbi : bent M T a.ent = some bi) (hen : T.ent? bi = some en) {k : Nat}
    (hkl : k < (s.rows a.ent).length) {rd : Read} {ki : Nat} (hplace : rd.place = .parent ki)
    (hq : rd.quants = []) {g : Built.Pred} {pb ov : Nat} {rest : List Built.Pred}
    (hg : isParentRead g = some (pb, ov, rest))
    (hmatch : readsParentAs M T β.intMax e bi rd (pb, ov, rest) = true) (t : Built.State)
    (bd : List Nat) (hbd : bd.getD 0 0 = k) :
    T.eval (enc1 M T s) t bd [] g = M.readHolds s a.ent k (s.row a.ent k) none rd := by
  rw [isParentRead_some hg]
  simp only [readsParentAs, hplace] at hmatch
  cases hkey : e.keys[ki]? with
  | none => simp [hkey] at hmatch
  | some key =>
  cases hpe : M.ents[key.parent]? with
  | none => simp [hkey, hpe] at hmatch
  | some pe =>
  cases hpb : bent M T key.parent with
  | none => simp [hkey, hpe, hpb] at hmatch
  | some pb' =>
  cases hpen : T.ent? pb' with
  | none => simp [hkey, hpe, hpb, hpen] at hmatch
  | some pen =>
  cases hov : ownerVar T bi pb' with
  | none => simp [hkey, hpe, hpb, hpen, hov] at hmatch
  | some ov' =>
  simp only [hkey, hpe, hpb, hpen, hov, Bool.and_eq_true, beq_iff_eq] at hmatch
  obtain ⟨⟨⟨rfl, rfl⟩, hloc⟩, hvals⟩ := hmatch
  have hks : k < en.slots := by
    have hm : ment M T bi = some a.ent := ment_of_bent hc.mnames hbi
    exact (hI bi en a.ent e hen hm he).2.1 ▸ hkl
  obtain ⟨x, hx, hdom, hown⟩ := owner_cmp hc hI he hbi hen hkey hpb hov hks
  have hcmp : ∀ j, T.eval (enc1 M T s) t bd [j]
      (.cmp (.slot ov (.param 0)) .eq (.index (.bound 0))) =
        ((s.row a.ent k).owners.getD ki none == some j) := by
    intro j
    simp only [TS.eval, TS.operand, TS.slotAt, hbd, hx, Option.map_some, hdom,
      compareOps, List.getD_cons_zero]
    exact hown j
  have hmp : ment M T pb = some key.parent := ment_of_bent hc.mnames hpb
  have hplen := (hI pb pen key.parent pe hpen hmp hpe).2.1
  cases hp : (s.row a.ent k).owners.getD ki none with
  | none =>
    have hp' : (s.row a.ent k).owners[ki]?.getD none = none := by
      simpa [List.getD_eq_getElem?_getD] using hp
    simp only [Model.readHolds, hplace, he, hkey, Option.bind_some, List.getD_eq_getElem?_getD, hp']
    simp only [TS.eval, hpen, Option.map_some, Option.getD_some, List.nil_append]
    rw [Bool.eq_false_iff]
    intro h
    obtain ⟨j, -, hj⟩ := any_range_iff.mp h
    simp only [Bool.and_eq_true, List.attach_cons, List.all_cons] at hj
    have := hj.2.1
    rw [hcmp, hp] at this
    simp at this
  | some p =>
  have hrhs : M.readHolds s a.ent k (s.row a.ent k) none rd =
      ((s.row key.parent p).ex == .present && rd.body.eval (s.row key.parent p)) := by
    have hp' : (s.row a.ent k).owners[ki]?.getD none = some p := by
      simpa [List.getD_eq_getElem?_getD] using hp
    simp [Model.readHolds, hplace, hq, he, hkey, hp']
  rw [hrhs]
  simp only [TS.eval, hpen, Option.map_some, Option.getD_some, List.nil_append]
  rw [Bool.eq_iff_iff, any_range_iff]
  simp only [Bool.and_eq_true, List.attach_cons, List.all_cons, List.all_eq_true]
  have hpres := fun j (hj : j < pen.slots) => present_enc1 hc hI hpe hpb hpen hj
  have hrest := fun j (hj : j < pen.slots) hjp =>
    rest_iff hc hI hpe hpb hpen hloc hvals t bd (rd := rd) hj hjp
  constructor
  · rintro ⟨j, hj, hpr, hc1, hr⟩
    rw [hcmp, hp] at hc1
    simp only [beq_iff_eq, Option.some.injEq] at hc1
    subst hc1
    rw [hpres _ hj] at hpr
    have hjp : (s.row key.parent p).ex = .present := by simpa using hpr
    refine ⟨by simpa using hjp, ?_⟩
    apply (hrest p hj hjp).mp
    intro g hg
    exact hr ⟨g, List.mem_cons_of_mem _ hg⟩ (List.mem_map.mpr ⟨⟨g, hg⟩, List.mem_attach _ _, rfl⟩)
  · rintro ⟨hpr, hb⟩
    have hjp : (s.row key.parent p).ex = .present := by simpa using hpr
    have hpl : p < (s.rows key.parent).length := Classical.byContradiction fun hn => by
      simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt hn)] at hjp
    have hj : p < pen.slots := hplen ▸ hpl
    refine ⟨p, hj, by rw [hpres p hj]; simpa using hjp, by rw [hcmp, hp]; simp, ?_⟩
    intro x hx
    obtain ⟨⟨g, hg⟩, -, rfl⟩ := List.mem_map.mp hx
    exact ((hrest p hj hjp).mpr hb) g hg

theorem isChildRead_some {g : Built.Pred} {cb ov : Nat} {rest : List Built.Pred}
    (h : isChildRead g = some (cb, ov, rest)) : ∃ ix : Built.At, (ix = .param 0 ∨ ix = .next 0) ∧
      g = .any cb (.and (.cmp (.slot ov (.bound 0)) .eq (.index ix) :: rest)) := by
  unfold isChildRead at h
  split at h
  · cases h; exact ⟨_, Or.inl rfl, rfl⟩
  · cases h; exact ⟨_, Or.inr rfl, rfl⟩
  · cases h

/-- A child read and the built guard the check paired with it read alike on `enc1 s`: some
present child row names slot `k` on the key and satisfies the read's body. -/
theorem child_read_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {i k : Nat} {now : Row} {rd : Read} {c ki : Nat} (hplace : rd.place = .child c ki)
    (hq : rd.quants = []) {g : Built.Pred} {cb ov : Nat} {rest : List Built.Pred}
    (hg : isChildRead g = some (cb, ov, rest))
    (hmatch : readsChildAs M T β.intMax rd (cb, ov, rest) = true) (t : Built.State)
    (bd : List Nat) (hbd : bd.getD 0 0 = k) :
    T.eval (enc1 M T s) t bd [] g = M.readHolds s i k now none rd := by
  obtain ⟨ix, hat, rfl⟩ := isChildRead_some hg
  simp only [readsChildAs, hplace] at hmatch
  cases hce : M.ents[c]? with
  | none => simp [hce] at hmatch
  | some ce =>
  cases hcb : bent M T c with
  | none => simp [hce, hcb] at hmatch
  | some cb' =>
  cases hkey : ce.keys[ki]? with
  | none => simp [hce, hcb, hkey] at hmatch
  | some key =>
  cases hpb : bent M T key.parent with
  | none => simp [hce, hcb, hkey, hpb] at hmatch
  | some pb =>
  cases hcen : T.ent? cb' with
  | none => simp [hce, hcb, hkey, hpb, hcen] at hmatch
  | some cen =>
  cases hov : ownerVar T cb' pb with
  | none => simp [hce, hcb, hkey, hpb, hcen, hov] at hmatch
  | some ov' =>
  simp only [hce, hcb, hkey, hpb, hcen, hov, Bool.and_eq_true, beq_iff_eq] at hmatch
  obtain ⟨⟨⟨rfl, rfl⟩, hloc⟩, hvals⟩ := hmatch
  have hmc : ment M T cb = some c := ment_of_bent hc.mnames hcb
  have hclen := (hI cb cen c ce hcen hmc hce).2.1
  have hcmp : ∀ j, j < cen.slots → T.eval (enc1 M T s) t bd [j]
      (.cmp (.slot ov (.bound 0)) .eq (.index ix)) =
        ((s.row c j).owners.getD ki none == some k) := by
    intro j hj
    obtain ⟨x, hx, hdom, hown⟩ := owner_cmp hc hI hce hcb hcen hkey hpb hov hj
    rcases hat with rfl | rfl <;>
    · simp only [TS.eval, TS.operand, TS.slotAt, hbd, hx, Option.map_some, hdom,
        compareOps, List.getD_cons_zero]
      exact hown k
  have hpres := fun j (hj : j < cen.slots) => present_enc1 hc hI hce hcb hcen hj
  have hrest := fun j (hj : j < cen.slots) hjp =>
    rest_iff hc hI hce hcb hcen hloc hvals t bd (rd := rd) hj hjp
  simp only [Model.readHolds, hplace, hq, List.all_nil, Bool.and_true]
  simp only [TS.eval, hcen, Option.map_some, Option.getD_some, List.nil_append]
  rw [Bool.eq_iff_iff, any_range_iff, any_range_iff, hclen]
  simp only [Bool.and_eq_true, List.attach_cons, List.all_cons, List.all_eq_true]
  constructor
  · rintro ⟨j, hj, hpr, hc1, hr⟩
    rw [hcmp j hj] at hc1
    rw [hpres _ hj] at hpr
    have hjp : (s.row c j).ex = .present := by simpa using hpr
    refine ⟨j, hj, ⟨hpr, hc1⟩, ?_⟩
    apply (hrest j hj hjp).mp
    intro g hg
    exact hr ⟨g, List.mem_cons_of_mem _ hg⟩ (List.mem_map.mpr ⟨⟨g, hg⟩, List.mem_attach _ _, rfl⟩)
  · rintro ⟨j, hj, ⟨hpr, hc1⟩, hb⟩
    have hjp : (s.row c j).ex = .present := by simpa using hpr
    refine ⟨j, hj, by rw [hpres j hj]; exact hpr, by rw [hcmp j hj]; exact hc1, ?_⟩
    intro x hx
    obtain ⟨⟨g, hg⟩, -, rfl⟩ := List.mem_map.mp hx
    exact ((hrest j hj hjp).mpr hb) g hg

/-! ## The built guards of a `Core₂ₐ` action -/

theorem place_of_readsParentAs {e : Ent} {bi m : Nat} {rd : Read} {g : Nat × Nat × List Pred}
    (h : readsParentAs M T m e bi rd g = true) : ∃ ki, rd.place = .parent ki := by
  unfold readsParentAs at h
  split at h
  · exact ⟨_, by assumption⟩
  · cases h

theorem place_of_readsChildAs {m : Nat} {rd : Read} {g : Nat × Nat × List Pred}
    (h : readsChildAs M T m rd g = true) : ∃ c ki, rd.place = .child c ki := by
  unfold readsChildAs at h
  split at h
  · exact ⟨_, _, by assumption⟩
  · cases h

theorem place_of_readsFreeAs {m : Nat} {rd : Read} {g : Nat × List Pred}
    (h : readsFreeAs M T m rd g = true) : ∃ c, rd.place = .free c := by
  unfold readsFreeAs at h
  split at h
  · exact ⟨_, by assumption⟩
  · cases h

theorem isFreeRead_some {g : Built.Pred} {fb : Nat} {rest : List Built.Pred}
    (h : isFreeRead g = some (fb, rest)) : g = .any fb (.and rest) := by
  unfold isFreeRead at h
  split at h
  · cases h
  · split at h
    · cases h; rfl
    · cases h

/-- A free read and the built guard the check paired with it read alike on `enc1 s`: some
present row satisfies the read's body. -/
theorem free_read_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {i k : Nat} {now : Row} {rd : Read} {c : Nat} (hplace : rd.place = .free c)
    (hq : rd.quants = []) {g : Built.Pred} {fb : Nat} {rest : List Built.Pred}
    (hg : isFreeRead g = some (fb, rest))
    (hmatch : readsFreeAs M T β.intMax rd (fb, rest) = true) (t : Built.State)
    (bd : List Nat) :
    T.eval (enc1 M T s) t bd [] g = M.readHolds s i k now none rd := by
  rw [isFreeRead_some hg]
  simp only [readsFreeAs, hplace] at hmatch
  cases hce : M.ents[c]? with
  | none => simp [hce] at hmatch
  | some ce =>
  cases hcb : bent M T c with
  | none => simp [hce, hcb] at hmatch
  | some cb' =>
  cases hcen : T.ent? cb' with
  | none => simp [hce, hcb, hcen] at hmatch
  | some cen =>
  simp only [hce, hcb, hcen, Bool.and_eq_true, beq_iff_eq] at hmatch
  obtain ⟨⟨rfl, hloc⟩, hvals⟩ := hmatch
  have hmc : ment M T fb = some c := ment_of_bent hc.mnames hcb
  have hclen := (hI fb cen c ce hcen hmc hce).2.1
  have hpres := fun j (hj : j < cen.slots) => present_enc1 hc hI hce hcb hcen hj
  have hrest := fun j (hj : j < cen.slots) hjp =>
    rest_iff hc hI hce hcb hcen hloc hvals t bd (rd := rd) hj hjp
  simp only [Model.readHolds, hplace, hq, List.all_nil, Bool.and_true]
  simp only [TS.eval, hcen, Option.map_some, Option.getD_some, List.nil_append]
  rw [Bool.eq_iff_iff, any_range_iff, any_range_iff, hclen]
  simp only [Bool.and_eq_true, List.all_eq_true]
  constructor
  · rintro ⟨j, hj, hpr, hr⟩
    rw [hpres _ hj] at hpr
    have hjp : (s.row c j).ex = .present := by simpa using hpr
    refine ⟨j, hj, hpr, ?_⟩
    apply (hrest j hj hjp).mp
    intro g hg
    exact hr ⟨g, hg⟩ (List.mem_attach _ _)
  · rintro ⟨j, hj, hpr, hb⟩
    have hjp : (s.row c j).ex = .present := by simpa using hpr
    refine ⟨j, hj, by rw [hpres j hj]; exact hpr, ?_⟩
    intro ⟨g, hg⟩ _
    exact ((hrest j hj hjp).mpr hb) g hg

theorem operand_param {e q : Nat} {x : Built.Term} (hx : Built.Term.paramLocal T e q x = true)
    {s t s' t' : Built.State} {P P' B B' : List Nat}
    (hs : ∀ v, OfEnt T e v → getV s v (P.getD q 0) = getV s' v (P'.getD q 0)) :
    T.operand s t P B x = T.operand s' t' P' B' x := by
  match x, hx with
  | .slot v (.param q'), hx =>
    simp only [Built.Term.paramLocal, Bool.and_eq_true, beq_iff_eq] at hx
    obtain ⟨hq, hm⟩ := hx
    have hv : OfEnt T e v := by
      cases hvar : T.var? v with
      | none => simp [hvar] at hm
      | some y =>
        rw [hvar] at hm
        refine ⟨y, hvar, ?_⟩
        cases hk : y.kind <;> simp_all
    simp only [TS.operand, TS.slotAt, hq]
    rw [hs v hv]
  | .lit _, _ => rfl
  | .int _, _ => rfl

theorem eval_param {e q : Nat} {s t s' t' : Built.State} {P P' B B' : List Nat}
    (hs : ∀ v, OfEnt T e v → getV s v (P.getD q 0) = getV s' v (P'.getD q 0)) :
    ∀ (p : Built.Pred), Built.Pred.paramLocal T e q p →
      T.eval s t P B p = T.eval s' t' P' B' p
  | .tt, _ => by simp [TS.eval]
  | .ff, _ => by simp [TS.eval]
  | .cmp l op r, h => by
    simp only [Built.Pred.paramLocal, Bool.and_eq_true] at h
    simp only [TS.eval]
    rw [operand_param (t := t) (t' := t') (B := B) (B' := B') h.1 hs,
      operand_param (t := t) (t' := t') (B := B) (B' := B') h.2 hs]
  | .inn x ys, h => by
    simp only [Built.Pred.paramLocal, Bool.and_eq_true, List.all_eq_true] at h
    simp only [TS.eval]
    rw [operand_param (t := t) (t' := t') (B := B) (B' := B') h.1 hs]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_param (t := t) (t' := t') (B := B) (B' := B') (h.2 y hy) hs]
  | .not p, h => by
    simp only [Built.Pred.paramLocal] at h
    simp only [TS.eval]
    rw [eval_param (t := t) (t' := t') (B := B) (B' := B') hs p h]
  | .and ps, h => by
    simp only [Built.Pred.paramLocal, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_param (t := t) (t' := t') (B := B) (B' := B') hs p (h ⟨p, hp⟩ (List.mem_attach _ _))
  | .or ps, h => by
    simp only [Built.Pred.paramLocal, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_param (t := t) (t' := t') (B := B) (B' := B') hs p (h ⟨p, hp⟩ (List.mem_attach _ _))
  | .all _ _, h => by simp [Built.Pred.paramLocal] at h
  | .any _ _, h => by simp [Built.Pred.paramLocal] at h
  | .count _ _ _ _, h => by simp [Built.Pred.paramLocal] at h

/-- The owner a create's binding `ps` gives the row on mandatory key `ki`: the parent bound at
that key's param, one of the slots `f` offers for it. -/
theorem fill_param {f : Key → List Nat} :
    ∀ {keys : List Key} {ps : List Nat} {ki : Nat} {key : Key},
      ps ∈ cartesian ((keys.filter (!·.optional)).map f) → keys[ki]? = some key →
      key.optional = false →
      ∃ p, (fillOwners keys ps).getD ki none = some p ∧ p ∈ f key ∧
        ps.getD ((keys.take ki).filter (!·.optional)).length 0 = p
  | [], _, _, _, _, hk, _ => by simp at hk
  | k :: ks, ps, ki, key, hps, hk, hopt => by
    cases ki with
    | zero =>
      simp only [List.getElem?_cons_zero, Option.some.injEq] at hk
      subst hk
      simp only [List.filter_cons, hopt, Bool.not_false, ↓reduceIte, List.map_cons, cartesian,
        List.mem_flatMap, List.mem_map] at hps
      obtain ⟨p, hp, ps', -, rfl⟩ := hps
      exact ⟨p, by simp [fillOwners, hopt], hp, by simp⟩
    | succ i =>
      simp only [List.getElem?_cons_succ] at hk
      cases hko : k.optional
      · simp only [List.filter_cons, hko, Bool.not_false, ↓reduceIte, List.map_cons, cartesian,
          List.mem_flatMap, List.mem_map] at hps
        obtain ⟨p0, -, ps', hps', rfl⟩ := hps
        obtain ⟨p, h1, h2, h3⟩ := fill_param hps' hk hopt
        refine ⟨p, by simpa [fillOwners, hko] using h1, h2, ?_⟩
        simpa [List.take_succ_cons, List.filter_cons, hko] using h3
      · simp only [List.filter_cons, hko, Bool.not_true, Bool.false_eq_true, ↓reduceIte] at hps
        obtain ⟨p, h1, h2, h3⟩ := fill_param hps hk hopt
        refine ⟨p, by simpa [fillOwners, hko] using h1, h2, ?_⟩
        simpa [List.take_succ_cons, List.filter_cons, hko] using h3

theorem place_of_readsCreateParentAs {m : Nat} {e : Ent} {rd : Read} {g : Pred}
    (h : readsCreateParentAs M T m e rd g = true) : ∃ ki, rd.place = .parent ki := by
  unfold readsCreateParentAs at h
  split at h
  · exact ⟨_, by assumption⟩
  · cases h

/-- A parent read of a create and the built guard the check paired with it read alike on
`enc1 s`, the parents bound to `ps`: the guard reads the parent at its param, and the model the
row's owner, the same present slot. -/
theorem create_parent_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {a : Act} {e : Ent} (he : M.ents[a.ent]? = some e) {rd : Read} {ki : Nat}
    (hplace : rd.place = .parent ki) (hq : rd.quants = []) {g : Built.Pred}
    (hmatch : readsCreateParentAs M T β.intMax e rd g = true) {k : Nat} {ps : List Nat}
    (hps : ps ∈ parentChoices e s) (t : Built.State) {now : Row}
    (hnow : now.owners = fillOwners e.keys ps) :
    T.eval (enc1 M T s) t (k :: ps) [] g = M.readHolds s a.ent k now none rd := by
  simp only [readsCreateParentAs, hplace] at hmatch
  cases hkey : e.keys[ki]? with
  | none => simp [hkey] at hmatch
  | some key =>
  cases hpe : M.ents[key.parent]? with
  | none => simp [hkey, hpe] at hmatch
  | some pe =>
  cases hpb : bent M T key.parent with
  | none => simp [hkey, hpe, hpb] at hmatch
  | some pb =>
  cases hpen : T.ent? pb with
  | none => simp [hkey, hpe, hpb, hpen] at hmatch
  | some pen =>
  simp only [hkey, hpe, hpb, hpen, Bool.and_eq_true, Bool.not_eq_true'] at hmatch
  obtain ⟨hopt, hloc, hvals⟩ := hmatch
  obtain ⟨p, hp, hpm, hpk⟩ := fill_param hps hkey hopt
  simp only [State.presentSlots, List.mem_filter, List.mem_range, beq_iff_eq] at hpm
  obtain ⟨hpl, hjp⟩ := hpm
  -- The model's read.
  have hrhs : M.readHolds s a.ent k now none rd = rd.body.eval (s.row key.parent p) := by
    have hp' : now.owners[ki]?.getD none = some p := by
      simpa [hnow, List.getD_eq_getElem?_getD] using hp
    simp [Model.readHolds, hplace, hq, he, hkey, hp', hjp]
  rw [hrhs]
  -- The built guard, on one row of the parent.
  have hmp : ment M T pb = some key.parent := ment_of_bent hc.mnames hpb
  obtain ⟨-, hplen, hprows⟩ := hI pb pen key.parent pe hpen hmp hpe
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hpen
  have hj : p < pen.slots := hplen ▸ hpl
  obtain ⟨-, -, -, hs, hpv, -, -⟩ := hprows _ (row_mem hpl)
  have hv := List.all_eq_true.mp hvals _ (hpv hjp)
  obtain ⟨⟨ex, xs⟩, hy⟩ := Option.isSome_iff_exists.mp hs
  have hy' : encRow T pb pe { ex := .present, vals := (s.row key.parent p).vals } = some (ex, xs) := by
    rw [← hy]; exact encRow_ev hjp.symm rfl
  simp only [hy', beq_iff_eq] at hv
  have hag := enc_agree_oneRow (M := M) (s := s) hpen ⟨xe, hxe, Or.inl hxk⟩ hj
    (by rw [hmp]; simp only [Option.bind_some, hpe]; exact hy)
  have hq1 : (k :: ps).getD (parentParam e ki) 0 = p := by simpa [parentParam] using hpk
  have hq0 : (List.replicate (parentParam e ki + 1) 0).getD (parentParam e ki) 0 = 0 := by simp
  rw [eval_param (t' := oneRow T pb pen ex xs) (s' := oneRow T pb pen ex xs)
      (P' := List.replicate (parentParam e ki + 1) 0) (B' := [])
      (fun v hv' => by
        rw [hq1, hq0]
        exact (getV_enc1_row (rowVar_of_ofEnt hv') p).trans (hag v hv')) g hloc, hv,
    Expr.eval_vals (x := s.row key.parent p) (y := { ex := .present, vals := (s.row key.parent p).vals }) rfl rd.body]

theorem slots_lt {a : Act} {s : State} {k : Nat} (h : k ∈ a.slots s) : k < (s.rows a.ent).length := by
  simp only [Act.slots] at h
  split at h
  · split at h
    · rename_i i hi
      simp only [List.mem_singleton] at h
      subst h
      exact (List.findIdx?_eq_some_iff_getElem.mp hi).1
    · simp at h
  · exact List.mem_range.mp (List.mem_filter.mp h).1

end RdraIsh.Deep
