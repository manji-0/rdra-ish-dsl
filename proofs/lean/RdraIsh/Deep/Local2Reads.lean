import RdraIsh.Deep.Local2Quant
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# A read of another row, read alike by `Core₂ₐ`'s model and built system

docs/design/lean-deep-compile.md, "Core₂". Each read of another row and the built guard the
check paired with it read the pre-state alike: a parent read of an update or a delete
(`parent_read_eval`), of a create (`create_parent_eval`), a child read (`child_read_eval`) and a
free read (`free_read_eval`). The read's body agrees on one row of the other entity
(`rest_iff`), and its quantifiers count alike (`quants_all`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-- A parent read and the built guard the check paired with it read alike on `enc1 s`: the
row's owner is a present parent slot whose row satisfies the read's body. -/
theorem any_congr_range {n : Nat} {f g : Nat → Bool} (h : ∀ j < n, f j = g j) :
    (List.range n).any f = (List.range n).any g := by
  rw [Bool.eq_iff_iff, List.any_eq_true, List.any_eq_true]
  constructor
  · rintro ⟨j, hj, hf⟩
    exact ⟨j, hj, (h j (List.mem_range.mp hj)) ▸ hf⟩
  · rintro ⟨j, hj, hg⟩
    exact ⟨j, hj, (h j (List.mem_range.mp hj)).symm ▸ hg⟩

/-- The rest of a guard on another row, at a present slot `j` of that row's entity: the read's
body and its quantifiers, which count from that row. -/
theorem rest_split (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s) {i bi : Nat}
    {ei : Ent} {en : Built.Ent} (hei : M.ents[i]? = some ei) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {rest : List Built.Pred} {rd : Read}
    (hloc : (rest.filter fun p => !isQuantPred p).all (Built.Pred.boundAt T bi 0) = true)
    (hqp : quantsPair M T β.intMax 1 (.bound 0) rd.quants (rest.filter isQuantPred) = true)
    (hvals : (rowVals T β.intMax bi ei).all (fun vals =>
        let x : Row := { ex := .present, vals }
        match encRow T bi ei x with
        | none => false
        | some (ex, xs) =>
          let S := oneRow T bi en ex xs
          ((rest.filter fun p => !isQuantPred p).all fun p => T.eval S S [] [0] p) ==
            rd.body.eval x) = true)
    (t : Built.State) (P : List Nat) {j : Nat} (hj : j < en.slots)
    (hjp : (s.row i j).ex = .present) :
    (rest.all fun g => T.eval (enc1 M T s) t P [j] g) =
      (rd.body.eval (s.row i j) &&
        rd.quants.all fun q => q.count.ok (s.linkedCount q j (s.row i j))) := by
  have h1 := rest_iff hc hI hei hb hen hloc hvals t P [] rfl hj hjp
  simp only [List.nil_append] at h1
  rw [all_partition (fun p => !isQuantPred p) _ rest]
  simp only [Bool.not_not]
  rw [h1, quants_all hc hI hqp t P [j] rfl (fun _ => rfl)]

/-- A parent read of an update or a delete and the built guard the check paired with it read
alike on `enc1 s`: the row's owner is a present parent slot whose row satisfies the read's body
and quantifiers. -/
theorem parent_read_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {a : Act} {e : Ent} {bi : Nat} {en : Built.Ent} (he : M.ents[a.ent]? = some e)
    (hbi : bent M T a.ent = some bi) (hen : T.ent? bi = some en) {k : Nat}
    (hkl : k < (s.rows a.ent).length) {rd : Read} {ki : Nat} (hplace : rd.place = .parent ki)
    {g : Built.Pred} {pb ov : Nat} {rest : List Built.Pred}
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
  obtain ⟨⟨⟨⟨rfl, rfl⟩, hloc⟩, hqp⟩, hvals⟩ := hmatch
  have hks : k < en.slots := by
    have hm : ment M T bi = some a.ent := ment_of_bent hc.mnames hbi
    exact (hI bi en a.ent e hen hm he).2.1 ▸ hkl
  obtain ⟨x, hx, hdom, hown⟩ := owner_cmp hc hI he hbi hen hkey hpb hov hks
  have hcmp : ∀ j, compareOps (T.operand (enc1 M T s) t bd [j] (.slot ov (.param 0))) .eq
      (T.operand (enc1 M T s) t bd [j] (.index (.bound 0))) =
        ((s.row a.ent k).owners.getD ki none == some j) := by
    intro j
    simp only [TS.operand, TS.slotAt, hbd, hx, Option.map_some, hdom, compareOps,
      List.getD_cons_zero]
    exact hown j
  have hmp : ment M T pb = some key.parent := ment_of_bent hc.mnames hpb
  have hplen := (hI pb pen key.parent pe hpen hmp hpe).2.1
  have hpres := fun j (hj : j < pen.slots) => present_enc1 hc hI hpe hpb hpen hj
  have hR := fun j (hj : j < pen.slots) hjp => rest_split hc hI hpe hpb hpen hloc hqp hvals t bd hj hjp
  simp only [TS.eval, hpen, Option.map_some, Option.getD_some, List.nil_append, all_attach',
    List.all_cons]
  cases hp : (s.row a.ent k).owners.getD ki none with
  | none =>
    simp only [Model.readHolds, hplace, he, hkey, Option.bind_some, hp]
    rw [Bool.eq_false_iff]
    intro h
    obtain ⟨j, -, hj⟩ := any_range_iff.mp h
    simp only [Bool.and_eq_true] at hj
    have := hj.2.1
    rw [hcmp, hp] at this
    simp at this
  | some p =>
  simp only [Model.readHolds, hplace, he, hkey, Option.bind_some, hp]
  rw [Bool.eq_iff_iff, any_range_iff]
  constructor
  · rintro ⟨j, hj, h⟩
    simp only [Bool.and_eq_true] at h
    obtain ⟨hpr, hc1, hr⟩ := h
    rw [hcmp, hp] at hc1
    simp only [beq_iff_eq, Option.some.injEq] at hc1
    subst hc1
    rw [hpres _ hj] at hpr
    have hjp : (s.row key.parent p).ex = .present := by simpa using hpr
    rw [hR p hj hjp] at hr
    simp only [hpr, hr, Bool.and_self]
  · intro h
    simp only [Bool.and_eq_true] at h
    obtain ⟨hpr, hb⟩ := h
    have hjp : (s.row key.parent p).ex = .present := by simpa using hpr
    have hpl : p < (s.rows key.parent).length := Classical.byContradiction fun hn => by
      simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt hn)] at hjp
    have hj : p < pen.slots := hplen ▸ hpl
    refine ⟨p, hj, ?_⟩
    rw [hpres p hj, hcmp, hp, hR p hj hjp]
    simp only [hpr, Bool.and_eq_true] at hb ⊢
    simp [hb]

theorem isChildRead_some {g : Built.Pred} {cb ov : Nat} {rest : List Built.Pred}
    (h : isChildRead g = some (cb, ov, rest)) : ∃ ix : Built.At, (ix = .param 0 ∨ ix = .next 0) ∧
      g = .any cb (.and (.cmp (.slot ov (.bound 0)) .eq (.index ix) :: rest)) := by
  unfold isChildRead at h
  split at h
  · cases h; exact ⟨_, Or.inl rfl, rfl⟩
  · cases h; exact ⟨_, Or.inr rfl, rfl⟩
  · cases h

/-- A child read and the built guard the check paired with it read alike on `enc1 s`: some
present child row names slot `k` on the key and satisfies the read's body and quantifiers. -/
theorem child_read_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {i k : Nat} {now : Row} {rd : Read} {c ki : Nat} (hplace : rd.place = .child c ki)
    {g : Built.Pred} {cb ov : Nat} {rest : List Built.Pred}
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
  obtain ⟨⟨⟨⟨rfl, rfl⟩, hloc⟩, hqp⟩, hvals⟩ := hmatch
  have hmc : ment M T cb = some c := ment_of_bent hc.mnames hcb
  have hclen := (hI cb cen c ce hcen hmc hce).2.1
  have hcmp : ∀ j, j < cen.slots →
      compareOps (T.operand (enc1 M T s) t bd [j] (.slot ov (.bound 0))) .eq
        (T.operand (enc1 M T s) t bd [j] (.index ix)) =
        ((s.row c j).owners.getD ki none == some k) := by
    intro j hj
    obtain ⟨x, hx, hdom, hown⟩ := owner_cmp hc hI hce hcb hcen hkey hpb hov hj
    rcases hat with rfl | rfl <;>
    · simp only [TS.operand, TS.slotAt, hbd, hx, Option.map_some, hdom, compareOps,
        List.getD_cons_zero]
      exact hown k
  simp only [Model.readHolds, hplace]
  simp only [TS.eval, hcen, Option.map_some, Option.getD_some, List.nil_append, all_attach',
    List.all_cons]
  rw [hclen]
  apply any_congr_range
  intro j hj
  rw [present_enc1 hc hI hce hcb hcen hj, hcmp j hj]
  cases hp : (s.row c j).ex == .present
  · simp
  · have hjp : (s.row c j).ex = .present := by simpa using hp
    rw [rest_split hc hI hce hcb hcen hloc hqp hvals t bd hj hjp]
    simp only [Bool.true_and]

/-- A free read and the built guard the check paired with it read alike on `enc1 s`: some
present row satisfies the read's body and quantifiers. -/
theorem free_read_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {i k : Nat} {now : Row} {rd : Read} {c : Nat} (hplace : rd.place = .free c)
    {g : Built.Pred} {fb : Nat} {rest : List Built.Pred}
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
  obtain ⟨⟨⟨rfl, hloc⟩, hqp⟩, hvals⟩ := hmatch
  have hmc : ment M T fb = some c := ment_of_bent hc.mnames hcb
  have hclen := (hI fb cen c ce hcen hmc hce).2.1
  simp only [Model.readHolds, hplace]
  simp only [TS.eval, hcen, Option.map_some, Option.getD_some, List.nil_append, all_attach']
  rw [hclen]
  apply any_congr_range
  intro j hj
  rw [present_enc1 hc hI hce hcb hcen hj]
  cases hp : (s.row c j).ex == .present
  · simp
  · have hjp : (s.row c j).ex = .present := by simpa using hp
    rw [rest_split hc hI hce hcb hcen hloc hqp hvals t bd hj hjp]

/-- A parent read of a create and the built guard the check paired with it read alike on
`enc1 s`, the parents bound to `ps`: the guard reads the parent at its param, and the model the
row's owner, the same present slot; their quantifiers count from it alike. -/
theorem create_parent_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {a : Act} {e : Ent} (he : M.ents[a.ent]? = some e) {rd : Read} {ki : Nat}
    (hplace : rd.place = .parent ki) {g : Built.Pred}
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
  obtain ⟨hopt, ⟨hloc, hqp⟩, hvals⟩ := hmatch
  obtain ⟨p, hp, hpm, hpk⟩ := fill_param hps hkey hopt
  simp only [State.presentSlots, List.mem_filter, List.mem_range, beq_iff_eq] at hpm
  obtain ⟨hpl, hjp⟩ := hpm
  -- The model's read.
  have hrhs : M.readHolds s a.ent k now none rd = (rd.body.eval (s.row key.parent p) &&
      rd.quants.all fun q => q.count.ok (s.linkedCount q p (s.row key.parent p))) := by
    have hp' : now.owners.getD ki none = some p := by rw [hnow]; exact hp
    simp only [Model.readHolds, hplace, he, hkey, Option.bind_some, hp', hjp, beq_self_eq_true,
      Bool.true_and]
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
  rw [eval_split, eval_param (t' := oneRow T pb pen ex xs) (s' := oneRow T pb pen ex xs)
      (P' := List.replicate (parentParam e ki + 1) 0) (B' := [])
      (fun v hv' => by
        rw [hq1, hq0]
        exact (getV_enc1_row (rowVar_of_ofEnt hv') p).trans (hag v hv')) _ hloc, hv,
    Expr.eval_vals (x := s.row key.parent p) (y := { ex := .present, vals := (s.row key.parent p).vals }) rfl rd.body,
    quants_all hc hI hqp t (k :: ps) [] rfl (fun _ => hq1)]

end RdraIsh.Deep
