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

theorem varStartOk_M2 : varStartOk (M2 M) T = varStartOk M T := by
  funext i c x
  simp only [varStartOk, created_M2]

theorem initOk1_M2 : initOk1 (M2 M) T β = initOk1 M T β := by
  simp only [initOk1, ownerStartOk_M2, varStartOk_M2, created_M2]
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
  obtain ⟨⟨⟨⟨hs, hk⟩, hp⟩, ha⟩, hpf⟩ := h
  simp only [Model.core1, M2, Bool.and_eq_true, List.all_eq_true, List.mem_map]
  refine ⟨⟨⟨⟨hs, hk⟩, hp⟩, ?_⟩, hpf⟩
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

theorem operand_bound {e d : Nat} {x : Built.Term} (hx : Built.Term.boundAt T e d x = true)
    {s t s' t' : Built.State} {P P' B B' : List Nat}
    (hs : ∀ v, OfEnt T e v → getV s v (B.getD d 0) = getV s' v (B'.getD d 0)) :
    T.operand s t P B x = T.operand s' t' P' B' x := by
  match x, hx with
  | .slot v (.bound d'), hx =>
    simp only [Built.Term.boundAt, Bool.and_eq_true, beq_iff_eq] at hx
    obtain ⟨hd, hm⟩ := hx
    have hv : OfEnt T e v := by
      cases hvar : T.var? v with
      | none => simp [hvar] at hm
      | some y =>
        rw [hvar] at hm
        refine ⟨y, hvar, ?_⟩
        cases hk : y.kind <;> simp_all
    simp only [TS.operand, TS.slotAt, hd]
    rw [hs v hv]
  | .lit _, _ => rfl
  | .int _, _ => rfl

theorem eval_bound {e d : Nat} {s t s' t' : Built.State} {P P' B B' : List Nat}
    (hs : ∀ v, OfEnt T e v → getV s v (B.getD d 0) = getV s' v (B'.getD d 0)) :
    ∀ (p : Built.Pred), Built.Pred.boundAt T e d p →
      T.eval s t P B p = T.eval s' t' P' B' p
  | .tt, _ => by simp [TS.eval]
  | .ff, _ => by simp [TS.eval]
  | .cmp l op r, h => by
    simp only [Built.Pred.boundAt, Bool.and_eq_true] at h
    simp only [TS.eval]
    rw [operand_bound (t := t) (t' := t') (P := P) (P' := P') h.1 hs,
      operand_bound (t := t) (t' := t') (P := P) (P' := P') h.2 hs]
  | .inn x ys, h => by
    simp only [Built.Pred.boundAt, Bool.and_eq_true, List.all_eq_true] at h
    simp only [TS.eval]
    rw [operand_bound (t := t) (t' := t') (P := P) (P' := P') h.1 hs]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_bound (t := t) (t' := t') (P := P) (P' := P') (h.2 y hy) hs]
  | .not p, h => by
    simp only [Built.Pred.boundAt] at h
    simp only [TS.eval]
    rw [eval_bound (t := t) (t' := t') (P := P) (P' := P') hs p h]
  | .and ps, h => by
    simp only [Built.Pred.boundAt, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_bound (t := t) (t' := t') (P := P) (P' := P') hs p (h ⟨p, hp⟩ (List.mem_attach _ _))
  | .or ps, h => by
    simp only [Built.Pred.boundAt, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_bound (t := t) (t' := t') (P := P) (P' := P') hs p (h ⟨p, hp⟩ (List.mem_attach _ _))
  | .all _ _, h => by simp [Built.Pred.boundAt] at h
  | .any _ _, h => by simp [Built.Pred.boundAt] at h
  | .count _ _ _ _, h => by simp [Built.Pred.boundAt] at h

theorem all_attach' {α : Type} (l : List α) (f : α → Bool) :
    (l.attach.all fun x => f x.val) = l.all f := by
  show l.attach.all (f ∘ Subtype.val) = _
  rw [← List.all_map, List.attach_map_subtype_val]

theorem all_congr_mem' {α : Type} {f g : α → Bool} :
    ∀ {l : List α}, (∀ x ∈ l, f x = g x) → l.all f = l.all g
  | [], _ => rfl
  | x :: l, h => by
    simp only [List.all_cons, h x (List.mem_cons_self ..),
      all_congr_mem' fun y hy => h y (List.mem_cons_of_mem _ hy)]

theorem all_partition {α : Type} (p f : α → Bool) (l : List α) :
    l.all f = ((l.filter p).all f && (l.filter (fun x => !p x)).all f) := by
  induction l with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.all_cons, List.filter_cons, ih]
    cases hp : p x <;> cases hf : f x <;> simp [hf, Bool.and_comm]

/-- A guard holds iff its part without quantifiers and its quantifiers do. -/
theorem eval_split (S t : Built.State) (P B : List Nat) (g : Built.Pred) :
    T.eval S t P B g =
      (T.eval S t P B (Built.Pred.split1 g) && (Built.Pred.split2 g).all (T.eval S t P B)) := by
  cases g with
  | and ps =>
    simp only [Built.Pred.split1, Built.Pred.split2, TS.eval, all_attach']
    rw [all_partition (fun p => !isQuantPred p) _ ps]
    simp only [Bool.not_not]
  | _ => simp [Built.Pred.split1, Built.Pred.split2]

theorem all_split (S t : Built.State) (P B : List Nat) :
    ∀ (l : List Built.Pred), l.all (T.eval S t P B) =
      ((l.map Built.Pred.split1).all (T.eval S t P B) &&
        (l.flatMap Built.Pred.split2).all (T.eval S t P B))
  | [] => rfl
  | g :: l => by
    rw [List.all_cons, eval_split S t P B g, all_split S t P B l, List.map_cons, List.all_cons,
      List.flatMap_cons, List.all_append]
    cases T.eval S t P B (Built.Pred.split1 g) <;>
      cases (Built.Pred.split2 g).all (T.eval S t P B) <;> simp

theorem getD_append_len {B : List Nat} {d j : Nat} (hB : B.length = d) :
    (B ++ [j]).getD d 0 = j := by
  subst hB
  simp [List.getD_eq_getElem?_getD]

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

/-- The body of a read of another row, as the check paired it with a built guard's `rest` read
at binder `d`: the two agree on a present row. -/
theorem rest_iff (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s) {i bi : Nat}
    {ei : Ent} {en : Built.Ent} (hei : M.ents[i]? = some ei) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {d : Nat} {rest : List Built.Pred} {rd : Read}
    (hloc : rest.all (Built.Pred.boundAt T bi d) = true)
    (hvals : (rowVals T β.intMax bi ei).all (fun vals =>
        let x : Row := { ex := .present, vals }
        match encRow T bi ei x with
        | none => false
        | some (ex, xs) =>
          let S := oneRow T bi en ex xs
          (rest.all fun p => T.eval S S [] (List.replicate (d + 1) 0) p) == rd.body.eval x) = true)
    (t : Built.State) (P B : List Nat) (hB : B.length = d) {j : Nat} (hj : j < en.slots)
    (hjp : (s.row i j).ex = .present) :
    (rest.all fun g => T.eval (enc1 M T s) t P (B ++ [j]) g) = rd.body.eval (s.row i j) := by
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
  have heq : ∀ g ∈ rest, T.eval (enc1 M T s) t P (B ++ [j]) g =
      T.eval (oneRow T bi en ex xs) (oneRow T bi en ex xs) [] (List.replicate (d + 1) 0) g := by
    intro g hg
    refine eval_bound (fun v hv' => ?_) g (hloc' g hg)
    rw [getD_append_len hB, show (List.replicate (d + 1) 0).getD d 0 = 0 by simp]
    exact (getV_enc1_row (rowVar_of_ofEnt hv') j).trans (hag v hv')
  rw [Expr.eval_vals (x := s.row i j) (y := { ex := .present, vals := (s.row i j).vals }) rfl rd.body,
    ← hv]
  exact all_congr_mem' heq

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
