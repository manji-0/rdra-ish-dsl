import RdraIsh.Deep.Local1Sound
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The initial states of a model that passes the local check of `Core₁`

Part 1 of the theorem for `Core₁`, and the first half of its Lemma I1: the built initial states
are the encodings of the model's (`inits_enc1`), and every model initial state satisfies `Inv1`
(`inits_inv1`). Owners start by D4's Any, Identity or Base (`Model.starts`) on the model's side
and by `Start` on the built side (`TS.startVals`); `ownerStartOk` ties the two.
-/

namespace RdraIsh.Deep

/-! ## Products -/

theorem foldr_cart {α β : Type} (f : α → List β) :
    ∀ (l : List α), l.foldr (fun a acc => (f a).flatMap fun c => acc.map (c :: ·)) [[]] =
      cartesian (l.map f)
  | [] => rfl
  | a :: l => by simp only [List.foldr_cons, List.map_cons, cartesian, foldr_cart f l]

theorem mem_cart {α : Type} : ∀ {ls : List (List α)} {l : List α},
    l ∈ cartesian ls ↔ ∃ h : l.length = ls.length, ∀ j (hj : j < l.length), l[j] ∈ ls[j]'(h ▸ hj)
  | [], l => by
    simp only [cartesian, List.mem_singleton, List.length_nil]
    constructor
    · rintro rfl; exact ⟨rfl, fun j hj => by simp at hj⟩
    · rintro ⟨h, -⟩; exact List.eq_nil_of_length_eq_zero h
  | xs :: rest, l => by
    simp only [cartesian, List.mem_flatMap, List.mem_map]
    constructor
    · rintro ⟨x, hx, l', hl', rfl⟩
      obtain ⟨hlen, hmem⟩ := (mem_cart (ls := rest)).mp hl'
      refine ⟨by simp [hlen], fun j hj => ?_⟩
      cases j with
      | zero => simpa using hx
      | succ j => simpa using hmem j (by simpa using hj)
    · rintro ⟨hlen, hmem⟩
      cases l with
      | nil => simp at hlen
      | cons x l' =>
        refine ⟨x, hmem 0 (by simp), l', (mem_cart (ls := rest)).mpr
          ⟨by simpa using hlen, fun j hj => hmem (j + 1) (by simp; omega)⟩, rfl⟩

variable {M : Model} {T : TS} {β : Bounds}

/-- The columns var `v` may start with (`TS.inits`'s `perVar`, with its product spelled
`cartesian`). -/
def perVar1 (T : TS) (v : Nat) (x : Var) : List (List Nat) :=
  let e := match x.kind with
    | .exists e => some e
    | .column e _ _ => some e
    | .owner c _ => some c
    | .run e _ => some e
    | .other => none
  match e.bind T.ent? with
  | none => [[x.base]]
  | some en =>
    if v == en.exists then [List.replicate en.slots (if en.pre then 1 else 0)]
    else if en.pre then cartesian ((List.range en.slots).map (T.startVals v))
    else [List.replicate en.slots x.base]

theorem inits_cart : T.inits = cartesian (T.vars.zipIdx.map fun p => perVar1 T p.2 p.1) := by
  rw [← foldr_cart]
  simp only [TS.inits]
  congr 1
  funext p acc
  obtain ⟨x, v⟩ := p
  simp only [perVar1, foldr_cart]
  rfl

end RdraIsh.Deep

/-! ## The model's initial states in `Core₁` -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem startVals_core1 (h : M.core1 = true) {i : Nat} {e : Ent} (he : e ∈ M.ents) :
    M.startVals i e = [e.baseVals] := by
  simp only [Model.core1, Bool.and_eq_true, List.all_eq_true] at h
  have hvar := h.1.1.1.2
  simp only [Model.startVals, Ent.baseVals]
  apply cartesian_single
  intro c hc
  have := hvar e he c hc
  simp only [Option.isNone_iff_eq_none] at this
  simp [this]

/-- The row of a slot of entity `i` in an initial state, with owners `os`. -/
def initRow (M : Model) (i : Nat) (e : Ent) (os : List (Option Nat)) : Row :=
  { ex := if M.created i then .absent else .present, vals := e.baseVals, owners := os }

theorem mem_inits1 (h : M.core1 = true) {s : State} :
    s ∈ M.inits β ↔ ∃ hl : s.length = M.ents.length, ∀ i (hi : i < s.length),
      ∃ hk : s[i].length = β.slots i, ∀ k (hk' : k < s[i].length),
        ∃ os ∈ cartesian ((M.ents[i]'(hl ▸ hi)).keys.map (M.starts β i k)),
          s[i][k] = initRow M i (M.ents[i]'(hl ▸ hi)) os := by
  simp only [Model.inits]
  rw [mem_cart]
  simp only [List.length_map, List.length_zipIdx]
  apply exists_congr; intro hl
  apply forall_congr'; intro i
  apply forall_congr'; intro hi
  simp only [List.getElem_map, List.getElem_zipIdx, Nat.zero_add]
  rw [mem_cart]
  simp only [List.length_map, List.length_range]
  apply exists_congr; intro hk
  apply forall_congr'; intro k
  apply forall_congr'; intro hk'
  simp only [List.getElem_map, List.getElem_range]
  rw [startVals_core1 h (List.getElem_mem _)]
  simp only [List.flatMap_cons, List.flatMap_nil, List.append_nil, List.mem_map]
  constructor
  · rintro ⟨os, hos, heq⟩; exact ⟨os, hos, heq.symm⟩
  · rintro ⟨os, hos, heq⟩; exact ⟨os, hos, heq.symm⟩

end RdraIsh.Deep

/-! ## What `initOk1` and `varsOk1` give -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem initOk1_ent (h : initOk1 M T β = true) {i bi : Nat} {e : Ent} {en : Built.Ent}
    (he : M.ents[i]? = some e) (hb : bent M T i = some bi) (hen : T.ent? bi = some en) :
    en.slots = β.slots i ∧ en.pre = !M.created i ∧ e.baseVals ∈ rowVals T β.intMax bi e ∧
      ∀ c ∈ e.cols, ∀ v, colVar T bi c.name = some v →
        ∃ x, T.var? v = some x ∧ encVal x.dom c.base = some x.base := by
  simp only [initOk1, Bool.and_eq_true, List.all_eq_true] at h
  have hi := h.2 (e, i) (List.mem_zipIdx_iff_getElem?.mpr he)
  simp only [hb, hen, Option.bind_some, Option.map_some, Bool.and_eq_true, beq_iff_eq,
    List.contains_eq_mem, decide_eq_true_eq, List.all_eq_true] at hi
  obtain ⟨⟨⟨⟨⟨hs, hp⟩, -⟩, -⟩, hr⟩, hc⟩ := hi
  refine ⟨hs, hp, hr, fun c hcm v hv => ?_⟩
  have := hc c hcm
  rw [hv] at this
  simp only at this
  cases hx : T.var? v with
  | none => simp [hx] at this
  | some x => exact ⟨x, rfl, by simpa [hx] using this⟩

theorem initOk1_start (h : initOk1 M T β = true) {v : Nat} {x : Var} (hx : T.var? v = some x)
    (hk : ∀ c p, x.kind ≠ .owner c p) : x.start = .base := by
  simp only [initOk1, Bool.and_eq_true, List.all_eq_true] at h
  have := h.1.2 x (List.mem_of_getElem? hx)
  cases hkx : x.kind with
  | owner c p => exact absurd hkx (hk c p)
  | _ => simpa [hkx] using this

/-- `initOk1` at a key: its owner var, the var's domain and its start (D4). -/
theorem initOk1_key_start (h : initOk1 M T β = true) {i bi : Nat} {e : Ent}
    {en : Built.Ent} (he : M.ents[i]? = some e) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {key : Key} (hkey : key ∈ e.keys) :
    ∃ pb ov x, bent M T key.parent = some pb ∧ ownerVar T bi pb = some ov ∧
      T.var? ov = some x ∧ x.dom = .inst pb key.optional ∧
      (if M.created i || (key.optional && M.created key.parent) then x.start = .base ∧ x.base = 0
       else if key.unique || key.minOne then x.start = .identity else x.start = .any) := by
  simp only [initOk1, Bool.and_eq_true, List.all_eq_true] at h
  have hi := h.2 (e, i) (List.mem_zipIdx_iff_getElem?.mpr he)
  simp only [hb, hen, Option.bind_some, Option.map_some, Bool.and_eq_true, List.all_eq_true] at hi
  have hs := hi.1.1.2 key hkey
  simp only [ownerStartOk] at hs
  split at hs
  · cases hs
  · rename_i pb hpb
    split at hs
    · cases hs
    · rename_i ov hov
      split at hs
      · cases hs
      · rename_i x hx
        simp only [Bool.and_eq_true, beq_iff_eq] at hs
        refine ⟨pb, ov, x, hpb, hov, hx, hs.1, ?_⟩
        have h2 := hs.2
        split
        · rename_i hcr
          rw [if_pos hcr] at h2
          simpa using h2
        · rename_i hcr
          rw [if_neg hcr] at h2
          split
          · rename_i hu; rw [if_pos hu] at h2; simpa using h2
          · rename_i hu; rw [if_neg hu] at h2; simpa using h2

/-- A built entity a var names has a model entity (`varsOk1`). -/
theorem ment_of_var1 (hvo : varsOk1 M T = true) {v e : Nat} {x : Var} {en : Built.Ent}
    (hx : T.var? v = some x) (hk : (∃ n b, x.kind = .column e n b) ∨ x.kind = .exists e ∨
      ∃ p, x.kind = .owner e p) (hen : T.ent? e = some en) :
    ∃ i, ment M T e = some i := by
  simp only [varsOk1, List.all_eq_true] at hvo
  have h := hvo x (List.mem_of_getElem? hx)
  have hfind : (M.ents.find? (·.name == en.name)).isSome = true := by
    rcases hk with ⟨n, b, hk⟩ | hk | ⟨p, hk⟩
    · simp only [hk, hen, Option.bind_some] at h
      cases hf : M.ents.find? (·.name == en.name) with
      | none => simp [hf] at h
      | some _ => rfl
    · simpa [hk, hen] using h
    · simp only [hk, hen, Option.bind_some] at h
      cases hf : M.ents.find? (·.name == en.name) with
      | none => simp [hf] at h
      | some _ => rfl
  have hidx : (M.ents.findIdx? (·.name == en.name)).isSome = true := by
    rw [List.findIdx?_isSome, List.any_eq_true]
    exact List.find?_isSome.mp hfind
  obtain ⟨i, hi⟩ := Option.isSome_iff_exists.mp hidx
  exact ⟨i, by simp [ment, hen, hi]⟩

/-- Every var of a model passing `varsOk1` is an existence, a column or an owner. -/
theorem kind_of_var1 (hvo : varsOk1 M T = true) {v : Nat} {x : Var} (hx : T.var? v = some x) :
    (∃ e, x.kind = .exists e) ∨ (∃ e n b, x.kind = .column e n b) ∨ ∃ c p, x.kind = .owner c p := by
  simp only [varsOk1, List.all_eq_true] at hvo
  have h := hvo x (List.mem_of_getElem? hx)
  cases hk : x.kind with
  | «exists» e => exact Or.inl ⟨e, rfl⟩
  | column e n b => exact Or.inr (Or.inl ⟨e, n, b, rfl⟩)
  | owner c p => exact Or.inr (Or.inr ⟨c, p, rfl⟩)
  | run e u => simp [hk] at h
  | other => simp [hk] at h

end RdraIsh.Deep

/-! ## Owners at their starts -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-- An owner from the value its var holds (`Domain::slot`). -/
def decOwner (key : Key) (n : Nat) : Option Nat :=
  if key.optional then (if n = 0 then none else some (n - 1)) else some n

theorem enc_decOwner (key : Key) (n : Nat) : encOwner key (decOwner key n) = n := by
  unfold decOwner encOwner
  cases ho : key.optional
  · simp
  · by_cases hn : n = 0
    · simp [hn]
    · simp [hn]; omega

/-- On a pre-existing entity, the owner starts of D4 encode to the var's starts and back. -/
theorem start_owner {i : Nat} (hcr : M.created i = false) {key : Key} {pb ov : Nat} {x : Var}
    {enp : Built.Ent} (hx : T.var? ov = some x) (hdom : x.dom = .inst pb key.optional)
    (henp : T.ent? pb = some enp) (hslots : enp.slots = β.slots key.parent)
    (hstart : if M.created i || (key.optional && M.created key.parent) then
        x.start = .base ∧ x.base = 0
      else if key.unique || key.minOne then x.start = .identity else x.start = .any) (k : Nat) :
    (∀ o ∈ M.starts β i k key, encOwner key o ∈ T.startVals ov k) ∧
      ∀ n ∈ T.startVals ov k, decOwner key n ∈ M.starts β i k key := by
  simp only [hcr, Bool.false_or] at hstart
  simp only [Model.starts, hcr, Bool.false_or, TS.startVals, hx]
  by_cases hb : (key.optional && M.created key.parent) = true
  · rw [if_pos hb] at hstart ⊢
    obtain ⟨hs, h0⟩ := hstart
    simp only [Bool.and_eq_true] at hb
    simp only [hs, List.mem_singleton, Key.base, hb.1, ↓reduceIte, forall_eq, h0]
    exact ⟨rfl, by simp [decOwner, hb.1]⟩
  · rw [if_neg hb] at hstart ⊢
    by_cases hu : (key.unique || key.minOne) = true
    · rw [if_pos hu] at hstart ⊢
      simp only [hstart, hdom, List.mem_singleton, forall_eq]
      cases ho : key.optional <;> simp [encOwner, decOwner, ho]
    · rw [if_neg hu] at hstart ⊢
      simp only [hstart, hdom, TS.domSize, henp, Option.map_some, Option.getD_some, hslots,
        List.mem_append, List.mem_range, List.mem_map]
      cases ho : key.optional
      · simp only [Bool.false_eq_true, ↓reduceIte, List.not_mem_nil, false_or, Nat.add_zero]
        refine ⟨?_, fun n hn => ⟨n, hn, by simp [decOwner, ho]⟩⟩
        rintro o ⟨q, hq, rfl⟩
        simpa [encOwner, ho] using hq
      · simp only [↓reduceIte, List.mem_singleton]
        refine ⟨?_, fun n hn => ?_⟩
        · rintro o (rfl | ⟨q, hq, rfl⟩)
          · simp [encOwner]
          · simp [encOwner, ho]; omega
        · by_cases hn0 : n = 0
          · left; simp [decOwner, ho, hn0]
          · right; exact ⟨n - 1, by omega, by simp [decOwner, ho, hn0]⟩

end RdraIsh.Deep

/-! ## Keys of owner vars -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem bent_of_name (hn : (T.ents.map (·.name)).Nodup' = true) {j p : Nat} {ej : Ent}
    {pe : Built.Ent} (hj : M.ents[j]? = some ej) (hp : T.ent? p = some pe)
    (hname : pe.name = ej.name) : bent M T j = some p := by
  simp only [bent, hj, Option.bind_some]
  have hpl : p < T.ents.length := (List.getElem?_eq_some_iff.mp hp).1
  have hpe : T.ents[p] = pe := (List.getElem?_eq_some_iff.mp hp).2
  rw [List.findIdx?_eq_some_iff_getElem]
  refine ⟨hpl, by simp [hpe, hname], fun q hq hqn => ?_⟩
  simp only [beq_iff_eq] at hqn
  have := nodup'_inj hn (i := q) (j := p) (by simp; omega) (by simpa using hpl)
    (by simp [hpe, hqn, hname])
  omega

/-- The key an owner var stands for (`varsOk1`). -/
theorem key_of_owner (hc : Base1 M T β) {v c p : Nat} {x : Var} (hx : T.var? v = some x)
    (hk : x.kind = .owner c p) :
    ∃ i ce, ment M T c = some i ∧ M.ents[i]? = some ce ∧ ∃ ki key, ce.keys[ki]? = some key ∧
      bent M T key.parent = some p ∧ keyIdx M T ce p = some ki := by
  have hvo := hc.vars
  have hvo' := hvo
  simp only [varsOk1, List.all_eq_true] at hvo'
  have h := hvo' x (List.mem_of_getElem? hx)
  simp only [hk] at h
  cases hcen : T.ent? c with
  | none => simp [hcen] at h
  | some cen =>
  cases hpen : T.ent? p with
  | none => simp [hcen, hpen] at h
  | some pen =>
  simp only [hcen, hpen, Option.bind_some] at h
  cases hf : M.ents.find? (·.name == cen.name) with
  | none => simp [hf] at h
  | some ce' =>
  simp only [hf, List.any_eq_true, beq_iff_eq] at h
  obtain ⟨key, hkm, hkn⟩ := h
  obtain ⟨i, hi⟩ := ment_of_var1 hvo hx (Or.inr (Or.inr ⟨p, hk⟩)) hcen
  obtain ⟨cen', ce, hcen', hce, hname⟩ := ment_name hi
  rw [hcen] at hcen'; cases hcen'
  -- `find?` finds the model entity of `c`'s name: the one `ment` names.
  have hce' : ce' = ce := by
    have hm' := List.mem_of_find?_eq_some hf
    have hn' : ce'.name = cen.name := by simpa using List.find?_some hf
    obtain ⟨j, hj, hje⟩ := List.getElem_of_mem hm'
    have hil : i < M.ents.length := (List.getElem?_eq_some_iff.mp hce).1
    have : j = i := nodup'_inj hc.mnames (by simpa using hj) (by simpa using hil)
      (by simp [hje, (List.getElem?_eq_some_iff.mp hce).2, hn', hname])
    subst this
    rw [List.getElem?_eq_getElem hj, hje] at hce
    exact Option.some.inj hce
  subst hce'
  have hpar := hc.core.parentLt ce' (List.mem_of_getElem? hce) key hkm
  have hpj : M.ents[key.parent]? = some M.ents[key.parent] := List.getElem?_eq_getElem hpar
  rw [hpj] at hkn
  simp only [Option.map_some, Option.some.injEq] at hkn
  have hb := bent_of_name hc.tnames hpj hpen hkn.symm
  obtain ⟨ki, hki⟩ := List.mem_iff_getElem?.mp hkm
  exact ⟨i, ce', hi, hce, ki, key, hki, hb,
    keyIdx_of hc.core hc.mnames (List.mem_of_getElem? hce) hki hb⟩

end RdraIsh.Deep

/-! ## The encoding of an initial state -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem eq_replicate {l : List Nat} {n c : Nat} (hl : l.length = n)
    (h : ∀ k < n, l.getD k 0 = c) : l = List.replicate n c := by
  apply List.ext_getElem (by simp [hl])
  intro k h1 h2
  have := h k (hl ▸ h1)
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h1, Option.getD_some] at this
  simp [this]

theorem row_init (hc1 : M.core1 = true) {s : State} (hs : s ∈ M.inits β) {i k : Nat}
    (hi : i < M.ents.length) (hk : k < β.slots i) :
    i < s.length ∧ (s.rows i).length = β.slots i ∧
      ∃ os ∈ cartesian ((M.ents[i]).keys.map (M.starts β i k)),
        s.row i k = initRow M i M.ents[i] os := by
  obtain ⟨hl, hrows⟩ := (mem_inits1 hc1).mp hs
  have hi' : i < s.length := hl ▸ hi
  obtain ⟨hlen, hrow⟩ := hrows i hi'
  have hsr : s.rows i = s[i] := by
    simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hi']
  refine ⟨hi', by rw [hsr, hlen], ?_⟩
  obtain ⟨os, hos, heq⟩ := hrow k (hlen ▸ hk)
  refine ⟨os, hos, ?_⟩
  simp only [State.row, hsr, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (hlen ▸ hk),
    Option.getD_some, heq]

theorem rows_length_init (hc1 : M.core1 = true) {s : State} (hs : s ∈ M.inits β) {i : Nat}
    (hi : i < M.ents.length) : (s.rows i).length = β.slots i := by
  obtain ⟨hl, hrows⟩ := (mem_inits1 hc1).mp hs
  have hi' : i < s.length := hl ▸ hi
  obtain ⟨hlen, -⟩ := hrows i hi'
  simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hi', hlen]

theorem length_init (hc1 : M.core1 = true) {s : State} (hs : s ∈ M.inits β) :
    s.length = M.ents.length := ((mem_inits1 hc1).mp hs).1

/-- The facts of a built entity of a var, at its model entity. -/
theorem ent_facts (hc : Base1 M T β) {e : Nat} {en : Built.Ent} (hen : T.ent? e = some en)
    {i : Nat} (hm : ment M T e = some i) :
    ∃ ce, M.ents[i]? = some ce ∧ i < M.ents.length ∧ bent M T i = some e ∧
      en.slots = β.slots i ∧ en.pre = !M.created i ∧ ce.baseVals ∈ rowVals T β.intMax e ce ∧
      ∀ c ∈ ce.cols, ∀ v, colVar T e c.name = some v →
        ∃ x, T.var? v = some x ∧ encVal x.dom c.base = some x.base := by
  obtain ⟨en', ce, hen', hce, -⟩ := ment_name hm
  rw [hen] at hen'; cases hen'
  have hb := bent_of_ment hc.tnames hm
  obtain ⟨h1, h2, h3, h4⟩ := initOk1_ent hc.init hce hb hen
  exact ⟨ce, hce, (List.getElem?_eq_some_iff.mp hce).1, hb, h1, h2, h3, h4⟩

/-- In an initial state, a row var of entity `e` holds at each slot its start: the entity's
existence present iff pre-existing, a column its base. -/
theorem getV_enc_init (hc : Base1 M T β) (hc1 : M.core1 = true) {s : State} (hs : s ∈ M.inits β) {v e : Nat}
    {x : Var} {en : Built.Ent} (hx : T.var? v = some x) (hvb : varEnt x = some e)
    (hen : T.ent? e = some en) {i : Nat} (hm : ment M T e = some i) {k : Nat} (hk : k < en.slots) :
    getV (enc M T s) v k = if v = en.exists then (if en.pre then 1 else 0) else x.base := by
  obtain ⟨ce, hce, hil, -, hslots, hpre, -, hcols⟩ := ent_facts hc hen hm
  have hce' : M.ents[i] = ce := (List.getElem?_eq_some_iff.mp hce).2
  obtain ⟨-, -, os, -, hrow⟩ := row_init hc1 hs hil (hslots ▸ hk)
  rw [hce'] at hrow
  obtain ⟨xs, hxs, hp⟩ := encRow_base hcols (if M.created i then .absent else .present)
  have hxs' : encRow T e ce (s.row i k) = some (encEx (if M.created i then .absent else .present), xs) := by
    rw [hrow, ← hxs]; exact encRow_ev rfl rfl
  rw [getV_enc hx hvb hen hk]
  simp only [hm, hce, Option.bind_some, hxs']
  by_cases hv : v = en.exists
  · rw [if_pos hv]
    obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
    simp only [rowValue, if_pos hv]
    rw [foldl_skip]
    · simp only [Option.getD_some, hpre]
      cases M.created i <;> rfl
    · intro q hq hqv
      obtain ⟨c, -, hcv⟩ := (encRow_spec hxs').2 q hq
      obtain ⟨z, b', hz, hzk⟩ := colVar_spec hcv
      rw [hqv, hv, hxe] at hz
      cases hz
      rw [hxk] at hzk
      cases hzk
  · rw [if_neg hv]
    simp only [rowValue, if_neg hv]
    rw [foldl_const]
    · rfl
    · intro q hq hqv
      obtain ⟨z, hz, hq2⟩ := hp q hq
      rw [hqv, hx] at hz
      cases hz
      exact hq2

end RdraIsh.Deep

/-! ## Each column of the encoding of an initial state is a start of its var -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem enc_col_none {s : State} {v e : Nat} {x : Var} (hx : T.var? v = some x)
    (hvb : varEnt x = some e) (hen : T.ent? e = none) : (enc M T s).getD v [] = [x.base] := by
  have hv : v < T.vars.length := (List.getElem?_eq_some_iff.mp hx).1
  have hxv : T.vars[v] = x := (List.getElem?_eq_some_iff.mp hx).2
  simp [enc, List.getD_eq_getElem?_getD, List.getElem?_zipIdx, List.getElem?_eq_getElem hv, hxv,
    hvb, hen]

theorem enc_col_owner {s : State} {v c p : Nat} {x : Var} (hx : T.var? v = some x)
    (hk : x.kind = .owner c p) : (enc M T s).getD v [] = [x.base] := by
  have hv : v < T.vars.length := (List.getElem?_eq_some_iff.mp hx).1
  have hxv : T.vars[v] = x := (List.getElem?_eq_some_iff.mp hx).2
  simp [enc, List.getD_eq_getElem?_getD, List.getElem?_zipIdx, List.getElem?_eq_getElem hv, hxv,
    varEnt, hk]

theorem enc1_col {s : State} {v : Nat} {x : Var} (hx : T.var? v = some x) :
    (enc1 M T s).getD v [] = ownerCols M T s v ((enc M T s).getD v []) := by
  have hv : v < (enc M T s).length := by rw [enc_length]; exact (List.getElem?_eq_some_iff.mp hx).1
  simp only [enc1]
  rw [zmap_getD _ _ hv]

/-- The existence var of a built entity is the only var of kind `exists` of it. -/
theorem exists_unique (hc : Base1 M T β) {v e : Nat} {x : Var} {en : Built.Ent}
    (hx : T.var? v = some x) (hk : x.kind = .exists e) (hen : T.ent? e = some en) :
    v = en.exists := by
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  have hn := hc.names
  simp only [namesOk, Bool.and_eq_true] at hn
  exact filterMap_inj hn.1.2 hx hxe (c := e) (by simp [hk]) (by simp [hxk])

theorem ne_exists_of_kind (hc : Base1 M T β) {v e : Nat} {x : Var} {en : Built.Ent}
    (hx : T.var? v = some x) (hk : ∀ e', x.kind ≠ .exists e') (hen : T.ent? e = some en) :
    v ≠ en.exists := by
  intro hv
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  rw [← hv, hx] at hxe
  cases hxe
  exact hk e hxk

/-- The encoded owner of a key, at a slot of an initial state, is a start of the key. -/
theorem owner_init (hc : Base1 M T β) (hc1 : M.core1 = true) {s : State}
    (hs : s ∈ M.inits β) {v c p : Nat} {x : Var} (hx : T.var? v = some x)
    (hk : x.kind = .owner c p) {en : Built.Ent} (hen : T.ent? c = some en) :
    ∃ i ce ki key, ment M T c = some i ∧ M.ents[i]? = some ce ∧ ce.keys[ki]? = some key ∧
      en.slots = β.slots i ∧ en.pre = !M.created i ∧
      (if M.created i || (key.optional && M.created key.parent) then x.start = .base ∧ x.base = 0
       else if key.unique || key.minOne then x.start = .identity else x.start = .any) ∧
      (∃ enp, T.ent? p = some enp ∧ enp.slots = β.slots key.parent) ∧
      x.dom = .inst p key.optional ∧
      ∀ k < en.slots, ∃ o ∈ M.starts β i k key,
        getV (enc1 M T s) v k = encOwner key o ∧ (s.row i k).owners.getD ki key.base = o := by
  obtain ⟨i, ce, hm, hce, ki, key, hkey, hb, hki⟩ := key_of_owner hc hx hk
  obtain ⟨ce2, hce2, hil, hbc, hslots, hpre, -, -⟩ := ent_facts hc hen hm
  rw [hce] at hce2; cases hce2
  obtain ⟨pb', ov', x', hpb', hov', hx', hdom, hstart⟩ :=
    initOk1_key_start hc.init hce hbc hen (List.mem_of_getElem? hkey)
  rw [hb] at hpb'; cases hpb'
  have := ownerVar_unique hc hov' hx hk
  subst this
  rw [hx] at hx'; cases hx'
  have hpl := hc.core.parentLt ce (List.mem_of_getElem? hce) key (List.mem_of_getElem? hkey)
  obtain ⟨enp, henp⟩ := ent_of_bent hb
  obtain ⟨hpslots, -⟩ := initOk1_ent hc.init (List.getElem?_eq_getElem hpl) hb henp
  refine ⟨i, ce, ki, key, hm, hce, hkey, hslots, hpre, hstart, ⟨enp, henp, hpslots⟩, hdom,
    fun k hks => ?_⟩
  have hce' : M.ents[i] = ce := (List.getElem?_eq_some_iff.mp hce).2
  obtain ⟨-, -, os, hos, hrow⟩ := row_init hc1 hs hil (hslots ▸ hks)
  rw [hce'] at hos hrow
  obtain ⟨hol, hom⟩ := mem_cart.mp hos
  have hkil : ki < ce.keys.length := (List.getElem?_eq_some_iff.mp hkey).1
  have hkey' : ce.keys[ki] = key := (List.getElem?_eq_some_iff.mp hkey).2
  have hoki : os.getD ki key.base = os[ki]'(by simp at hol; omega) := by
    simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (by simp at hol; omega : ki < os.length)]
  have hmem := hom ki (by simp at hol; omega)
  simp only [List.getElem_map, hkey'] at hmem
  refine ⟨os[ki]'(by simp at hol; omega), hmem, ?_, ?_⟩
  · rw [getV_enc1_owner hx hk hen hks]
    have hki' : ki < os.length := by simp at hol; omega
    simp [ownerAt, hm, hce, hki, hkey, hrow, initRow, List.getElem?_eq_getElem hki']
  · rw [hrow]; exact hoki

theorem col_init (hc : Base1 M T β) (hc1 : M.core1 = true) {s : State} (hs : s ∈ M.inits β)
    {v : Nat} {x : Var} (hx : T.var? v = some x) : (enc1 M T s).getD v [] ∈ perVar1 T v x := by
  rw [enc1_col hx]
  rcases kind_of_var1 hc.vars hx with ⟨e, hk⟩ | ⟨e, n, b, hk⟩ | ⟨c, p, hk⟩
  · have hrv : RowVar T v := ⟨x, hx, Or.inl ⟨e, hk⟩⟩
    rw [ownerCols_row hrv]
    have hvb : varEnt x = some e := by simp [varEnt, hk]
    cases hen : T.ent? e with
    | none => rw [enc_col_none hx hvb hen]; simp [perVar1, hk, hen]
    | some en =>
      have hv := exists_unique hc hx hk hen
      obtain ⟨i, hm⟩ := ment_of_var1 hc.vars hx (Or.inr (Or.inl hk)) hen
      simp only [perVar1, hk, hen, Option.bind_some, hv, beq_self_eq_true, ↓reduceIte,
        List.mem_singleton]
      apply eq_replicate (enc_var (hv ▸ hx) hvb hen)
      intro k hks
      have := getV_enc_init hc hc1 hs (hv ▸ hx) hvb hen hm hks
      simp only [getV, if_pos rfl] at this
      exact this
  · have hrv : RowVar T v := ⟨x, hx, Or.inr ⟨e, n, b, hk⟩⟩
    rw [ownerCols_row hrv]
    have hvb : varEnt x = some e := by simp [varEnt, hk]
    cases hen : T.ent? e with
    | none => rw [enc_col_none hx hvb hen]; simp [perVar1, hk, hen]
    | some en =>
      have hv := ne_exists_of_kind hc hx (fun e' h => by rw [hk] at h; cases h) hen
      obtain ⟨i, hm⟩ := ment_of_var1 hc.vars hx (Or.inl ⟨n, b, hk⟩) hen
      have hs0 := initOk1_start hc.init hx (fun c p h => by rw [hk] at h; cases h)
      have hent : ∀ k < en.slots, ((enc M T s).getD v []).getD k 0 = x.base := by
        intro k hks
        have := getV_enc_init hc hc1 hs hx hvb hen hm hks
        simp only [getV, if_neg hv] at this
        exact this
      have hlen := enc_var (M := M) (s := s) hx hvb hen
      have hvne : (v == en.exists) = false := by simpa using hv
      simp only [perVar1, hk, hen, Option.bind_some, hvne, Bool.false_eq_true, ↓reduceIte]
      split
      · rw [mem_cart]
        refine ⟨by rw [hlen]; simp, fun k hk' => ?_⟩
        have hk2 : k < en.slots := hlen ▸ hk'
        have h := hent k hk2
        rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hk', Option.getD_some] at h
        simp only [List.getElem_map, TS.startVals, hx, hs0, List.mem_singleton]
        exact h
      · rw [List.mem_singleton]
        exact eq_replicate hlen hent
  · rw [enc_col_owner hx hk]
    cases hen : T.ent? c with
    | none => simp [perVar1, hk, hen, ownerCols, hx]
    | some en =>
      have hv := ne_exists_of_kind hc hx (fun e' h => by rw [hk] at h; cases h) hen
      have hvne : (v == en.exists) = false := by simpa using hv
      obtain ⟨i, ce, ki, key, hm, hce, hkey, hslots, hpre, hstart, ⟨enp, henp, hpsl⟩, hdom, hval⟩ :=
        owner_init hc hc1 hs hx hk hen
      have hcol : ownerCols M T s v [x.base] =
          (List.range en.slots).map fun k => (ownerAt M T s c p k).getD x.base := by
        simp [ownerCols, hx, hk, hen]
      have hget : ∀ k < en.slots, (ownerAt M T s c p k).getD x.base = getV (enc1 M T s) v k := by
        intro k hks
        rw [getV_enc1_owner hx hk hen hks]
      rw [hcol]
      simp only [perVar1, hk, hen, Option.bind_some, hvne, Bool.false_eq_true, ↓reduceIte]
      split
      · rename_i hpr
        have hcr : M.created i = false := by rw [hpre] at hpr; simpa using hpr
        rw [mem_cart]
        refine ⟨by simp, fun k hk' => ?_⟩
        simp only [List.length_map, List.length_range] at hk'
        simp only [List.getElem_map, List.getElem_range, hget k hk']
        obtain ⟨o, ho, hgv, -⟩ := hval k hk'
        rw [hgv]
        exact (start_owner hcr hx hdom henp hpsl hstart k).1 o ho
      · rename_i hpr
        have hcr : M.created i = true := by rw [hpre] at hpr; simpa using hpr
        simp only [hcr, Bool.true_or, ↓reduceIte] at hstart
        rw [List.mem_singleton]
        apply eq_replicate (by simp)
        intro k hks
        simp only [List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_range hks,
          Option.map_some, Option.getD_some, hget k hks]
        obtain ⟨o, ho, hgv, -⟩ := hval k hks
        simp only [Model.starts, hcr, Bool.true_or, ↓reduceIte, List.mem_singleton] at ho
        rw [hgv, ho, hstart.2]
        cases hop : key.optional <;> simp [encOwner, Key.base, hop]

end RdraIsh.Deep

/-! ## The model's initial states encode to built ones, and satisfy `Inv1` -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem enc1_mem_inits (hc : Base1 M T β) (hc1 : M.core1 = true) {s : State}
    (hs : s ∈ M.inits β) : enc1 M T s ∈ T.inits := by
  rw [inits_cart, mem_cart]
  refine ⟨by simp [enc1, zmap_length, enc_length], fun v hv => ?_⟩
  have hvl : v < T.vars.length := by simpa [enc1, zmap_length, enc_length] using hv
  have hx : T.var? v = some T.vars[v] := List.getElem?_eq_getElem hvl
  have := col_init hc hc1 hs hx
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hv, Option.getD_some] at this
  simpa [List.getElem_zipIdx] using this

theorem starts_mand {i k : Nat} {key : Key} (hm : key.optional = false) {o : Option Nat}
    (ho : o ∈ M.starts β i k key) : o.isSome := by
  simp only [Model.starts] at ho
  split at ho
  · simp only [List.mem_singleton] at ho; subst ho; simp [Key.base, hm]
  · split at ho
    · simp only [List.mem_singleton] at ho; subst ho; rfl
    · simp only [hm, Bool.false_eq_true, ↓reduceIte, List.nil_append, List.mem_map] at ho
      obtain ⟨q, -, rfl⟩ := ho
      rfl

/-- The first half of Lemma I1 of `Core₁`: every initial state satisfies `Inv1`. -/
theorem inv_init1 (hc : Base1 M T β) (hc1 : M.core1 = true) {s : State}
    (hs : s ∈ M.inits β) : Inv1 M T β.intMax s := by
  intro bi en i e hen hm he
  obtain ⟨ce, hce, hil, -, hslots, -, hbase, hcols⟩ := ent_facts hc hen hm
  rw [he] at hce; cases hce
  have hlen := rows_length_init hc1 hs hil
  refine ⟨(length_init hc1 hs) ▸ hil, by rw [hlen, hslots], fun r hr => ?_⟩
  obtain ⟨k, hk, rfl⟩ := mem_rows_iff.mp hr
  rw [hlen] at hk
  obtain ⟨-, -, os, hos, hrow⟩ := row_init hc1 hs hil hk
  have hce' : M.ents[i] = e := (List.getElem?_eq_some_iff.mp he).2
  rw [hce'] at hos hrow
  rw [hrow]
  obtain ⟨hol, hom⟩ := mem_cart.mp hos
  simp only [List.length_map] at hol
  obtain ⟨xs, hxs, -⟩ := encRow_base hcols (if M.created i then .absent else .present)
  have henc : (encRow T bi e (initRow M i e os)).isSome := by
    rw [show encRow T bi e (initRow M i e os) =
        encRow T bi e { ex := if M.created i then .absent else .present, vals := e.baseVals }
        from encRow_ev rfl rfl, hxs]
    rfl
  refine ⟨rfl, hol, fun ki key hkey hmk => ?_, henc, fun _ => hbase,
    fun _ => rfl, fun habs => ?_⟩
  · have hki : ki < os.length := hol ▸ (List.getElem?_eq_some_iff.mp hkey).1
    have := hom ki hki
    simp only [List.getElem_map, (List.getElem?_eq_some_iff.mp hkey).2] at this
    simp only [initRow, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hki, Option.getD_some]
    exact starts_mand hmk this
  · have hcr : M.created i = true := by
      cases h : M.created i
      · simp [initRow, h] at habs
      · rfl
    simp only [initRow, Ent.baseOwners]
    apply List.ext_getElem (by simp [hol])
    intro j h1 h2
    have := hom j h1
    simp only [List.getElem_map, Model.starts, hcr, Bool.true_or, ↓reduceIte,
      List.mem_singleton] at this
    simp [this]

end RdraIsh.Deep

/-! ## Every built initial state is the encoding of a model one -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem getV_get {t : Built.State} {v k : Nat} (hk : k < (t.getD v []).length) :
    getV t v k = (t.getD v [])[k] := by
  unfold getV
  rw [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hk, Option.getD_some]

theorem col_of_inits {t : Built.State} (ht : t ∈ T.inits) :
    t.length = T.vars.length ∧ ∀ v x, T.var? v = some x → t.getD v [] ∈ perVar1 T v x := by
  rw [inits_cart, mem_cart] at ht
  obtain ⟨hl, hm⟩ := ht
  simp only [List.length_map, List.length_zipIdx] at hl
  refine ⟨hl, fun v x hx => ?_⟩
  have hvl : v < T.vars.length := (List.getElem?_eq_some_iff.mp hx).1
  have hxv : T.vars[v] = x := (List.getElem?_eq_some_iff.mp hx).2
  have := hm v (hl ▸ hvl)
  simp only [List.getElem_map, List.getElem_zipIdx, Nat.zero_add, hxv] at this
  simpa [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (hl ▸ hvl)] using this

/-- The starts of a var that starts at base are one column. -/
theorem perVar1_single {v : Nat} {x : Var} (hx : T.var? v = some x) (hs0 : x.start = .base) :
    ∃ c0, perVar1 T v x = [c0] := by
  have hsv : (fun k => T.startVals v k) = fun _ => [x.base] := by
    funext k; simp [TS.startVals, hx, hs0]
  simp only [perVar1]
  split
  · exact ⟨_, rfl⟩
  · split
    · exact ⟨_, rfl⟩
    · split
      · rename_i en _ _ _
        rw [show (List.range en.slots).map (T.startVals v) =
            (List.range en.slots).map fun _ => [x.base] from by rw [← hsv],
          cartesian_single (fun _ => [x.base]) (fun _ => x.base) _ (fun _ _ => rfl)]
        exact ⟨_, rfl⟩
      · exact ⟨_, rfl⟩

theorem perVar1_unique {v : Nat} {x : Var} (hx : T.var? v = some x)
    (hs0 : x.start = .base) : ∀ a ∈ perVar1 T v x, ∀ b ∈ perVar1 T v x, a = b := by
  obtain ⟨c0, h⟩ := perVar1_single hx hs0
  intro a ha b hb
  rw [h, List.mem_singleton] at ha hb
  rw [ha, hb]

theorem initOk1_bent (h : initOk1 M T β = true) {i : Nat} (hi : i < M.ents.length) :
    ∃ bi en, bent M T i = some bi ∧ T.ent? bi = some en := by
  simp only [initOk1, Bool.and_eq_true, List.all_eq_true] at h
  have := h.2 (M.ents[i], i) (List.mem_zipIdx_iff_getElem?.mpr (List.getElem?_eq_getElem hi))
  cases hb : bent M T i with
  | none => simp [hb] at this
  | some bi =>
    cases hen : T.ent? bi with
    | none => simp [hb, hen] at this
    | some en => exact ⟨bi, en, rfl, hen⟩

/-- The owners a built initial state gives slot `k` of entity `i`, decoded. -/
def decodeOwners (M : Model) (T : TS) (t : Built.State) (i k : Nat) : List (Option Nat) :=
  match M.ents[i]?, bent M T i with
  | some e, some bi => e.keys.map fun key =>
      decOwner key (getV t (((bent M T key.parent).bind (ownerVar T bi)).getD 0) k)
  | _, _ => []

/-- The model state whose owners `t` holds. -/
def stateOf (M : Model) (T : TS) (β : Bounds) (t : Built.State) : State :=
  M.ents.zipIdx.map fun (e, i) =>
    (List.range (β.slots i)).map fun k => initRow M i e (decodeOwners M T t i k)

theorem stateOf_row {t : Built.State} {i k : Nat} (hi : i < M.ents.length) (hk : k < β.slots i) :
    (stateOf M T β t).row i k = initRow M i M.ents[i] (decodeOwners M T t i k) := by
  simp [stateOf, State.row, State.rows, List.getD_eq_getElem?_getD, List.getElem?_zipIdx,
    List.getElem?_eq_getElem hi, hk]

/-- A key's decoded owner in a built initial state is one of its D4 starts. -/
theorem decode_start (hc : Base1 M T β) {t : Built.State} (ht : t ∈ T.inits) {i bi : Nat}
    {e : Ent} {en : Built.Ent} (he : M.ents[i]? = some e) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {key : Key} (hkey : key ∈ e.keys) {k : Nat}
    (hk : k < β.slots i) :
    decOwner key (getV t (((bent M T key.parent).bind (ownerVar T bi)).getD 0) k) ∈
      M.starts β i k key := by
  obtain ⟨pb, ov, x, hpb, hov, hx, hdom, hstart⟩ := initOk1_key_start hc.init he hb hen hkey
  simp only [hpb, Option.bind_some, hov, Option.getD_some]
  obtain ⟨y, hy, hyk⟩ := ownerVar_spec hov
  rw [hx] at hy; cases hy
  obtain ⟨hslots, hpre, -, -⟩ := initOk1_ent hc.init he hb hen
  have hcol := (col_of_inits ht).2 ov x hx
  have hv := ne_exists_of_kind hc hx (fun e' h => by rw [hyk] at h; cases h) hen
  have hvne : (ov == en.exists) = false := by simpa using hv
  simp only [perVar1, hyk, hen, Option.bind_some, hvne, Bool.false_eq_true, ↓reduceIte] at hcol
  have hks : k < en.slots := hslots ▸ hk
  split at hcol
  · rename_i hpr
    have hcr : M.created i = false := by rw [hpre] at hpr; simpa using hpr
    have hpl := hc.core.parentLt e (List.mem_of_getElem? he) key hkey
    obtain ⟨enp, henp⟩ := ent_of_bent hpb
    obtain ⟨hpsl, -⟩ := initOk1_ent hc.init (List.getElem?_eq_getElem hpl) hpb henp
    obtain ⟨hl, hm⟩ := mem_cart.mp hcol
    simp only [List.length_map, List.length_range] at hl
    have := hm k (hl ▸ hks)
    simp only [List.getElem_map, List.getElem_range] at this
    have hg : getV t ov k = (t.getD ov [])[k]'(hl ▸ hks) := getV_get _
    rw [hg]
    exact (start_owner hcr hx hdom henp hpsl hstart k).2 _ this
  · rename_i hpr
    have hcr : M.created i = true := by rw [hpre] at hpr; simpa using hpr
    simp only [hcr, Bool.true_or, ↓reduceIte] at hstart
    simp only [List.mem_singleton] at hcol
    have hg : getV t ov k = 0 := by
      rw [show getV t ov k = (t.getD ov []).getD k 0 from rfl, hcol]
      simp [hstart.2, hks]
    rw [hg]
    simp only [Model.starts, hcr, Bool.true_or, ↓reduceIte, List.mem_singleton]
    cases hop : key.optional <;> simp [decOwner, Key.base, hop]

theorem stateOf_mem (hc : Base1 M T β) (hc1 : M.core1 = true) {t : Built.State}
    (ht : t ∈ T.inits) : stateOf M T β t ∈ M.inits β := by
  rw [mem_inits1 hc1]
  have hl : (stateOf M T β t).length = M.ents.length := by simp [stateOf]
  refine ⟨hl, fun i hi => ?_⟩
  have hiM : i < M.ents.length := hl ▸ hi
  have hsi : (stateOf M T β t)[i] = (List.range (β.slots i)).map fun k =>
      initRow M i M.ents[i] (decodeOwners M T t i k) := by
    simp [stateOf, List.getElem_zipIdx]
  refine ⟨by simp [hsi], fun k hk => ?_⟩
  have hk' : k < β.slots i := by simpa [hsi] using hk
  obtain ⟨bi, en, hb, hen⟩ := initOk1_bent hc.init hiM
  have he : M.ents[i]? = some M.ents[i] := List.getElem?_eq_getElem hiM
  refine ⟨decodeOwners M T t i k, ?_, by simp [hsi]⟩
  rw [mem_cart]
  simp only [decodeOwners, he, hb, List.length_map]
  refine ⟨by simp, fun j hj => ?_⟩
  simp only [List.getElem_map]
  exact decode_start hc ht he hb hen (List.getElem_mem _) hk'

theorem enc1_stateOf (hc : Base1 M T β) (hc1 : M.core1 = true) {t : Built.State}
    (ht : t ∈ T.inits) : enc1 M T (stateOf M T β t) = t := by
  have hs := stateOf_mem hc hc1 ht
  obtain ⟨htl, htc⟩ := col_of_inits ht
  apply List.ext_getElem (by simp [enc1, zmap_length, enc_length, htl])
  intro v h1 h2
  have hvl : v < T.vars.length := htl ▸ h2
  obtain ⟨x, hx⟩ : ∃ x, T.var? v = some x := ⟨_, List.getElem?_eq_getElem hvl⟩
  have hA := col_init hc hc1 hs hx
  have hB := htc v x hx
  have hgA : (enc1 M T (stateOf M T β t)).getD v [] = (enc1 M T (stateOf M T β t))[v] := by
    simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h1]
  have hgB : t.getD v [] = t[v] := by
    simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h2]
  rw [← hgA, ← hgB]
  by_cases hko : ∃ c p, x.kind = .owner c p
  · obtain ⟨c, p, hk⟩ := hko
    cases hen : T.ent? c with
    | none =>
      simp only [perVar1, hk, hen, Option.bind_some, List.mem_singleton] at hA hB
      rw [hA, hB]
    | some en =>
      obtain ⟨i, ce, hm, hce, ki, key, hkey, hpb, hki⟩ := key_of_owner hc hx hk
      obtain ⟨ce2, hce2, hil, hbc, hslots, -, -, -⟩ := ent_facts hc hen hm
      rw [hce] at hce2; cases hce2
      have hlenA : ((enc1 M T (stateOf M T β t)).getD v []).length = en.slots := by
        rw [enc1_col hx, enc_col_owner hx hk]
        simp [ownerCols, hx, hk, hen]
      have hlenB : (t.getD v []).length = en.slots := by
        have hv := ne_exists_of_kind hc hx (fun e' h => by rw [hk] at h; cases h) hen
        have hvne : (v == en.exists) = false := by simpa using hv
        simp only [perVar1, hk, hen, Option.bind_some, hvne, Bool.false_eq_true, ↓reduceIte] at hB
        split at hB
        · simpa using (mem_cart.mp hB).1
        · simp only [List.mem_singleton] at hB; rw [hB]; simp
      apply List.ext_getElem (by rw [hlenA, hlenB])
      intro k k1 k2
      have hks : k < en.slots := hlenA ▸ k1
      have hA' : ((enc1 M T (stateOf M T β t)).getD v [])[k] = getV (enc1 M T (stateOf M T β t)) v k :=
        (getV_get k1).symm
      have hB' : (t.getD v [])[k] = getV t v k := (getV_get k2).symm
      rw [hA', hB', getV_enc1_owner hx hk hen hks]
      have hce' : M.ents[i] = ce := (List.getElem?_eq_some_iff.mp hce).2
      simp only [ownerAt, hm, hce, hki, hkey, Option.bind_some, Option.map_some, Option.getD_some]
      rw [stateOf_row hil (hslots ▸ hks)]
      have hkl : ki < ce.keys.length := (List.getElem?_eq_some_iff.mp hkey).1
      simp only [initRow, decodeOwners, hce, hbc, hce']
      simp only [List.getD_eq_getElem?_getD, List.getElem?_map, hkey, Option.map_some,
        Option.getD_some, hpb, Option.bind_some]
      obtain ⟨pb', ov', x', hpb', hov', hx', -, -⟩ :=
        initOk1_key_start hc.init hce hbc hen (List.mem_of_getElem? hkey)
      rw [hpb] at hpb'; cases hpb'
      have := ownerVar_unique hc hov' hx hk
      subst this
      simp only [hov', Option.getD_some]
      exact enc_decOwner key _
  · have hk : ∀ c p, x.kind ≠ .owner c p := fun c p h => hko ⟨c, p, h⟩
    exact perVar1_unique hx (initOk1_start hc.init hx hk) _ hA _ hB

end RdraIsh.Deep

/-! ## Part 1 of the theorem for `Core₁` -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem check1_core1 (h : check1 M T β = true) : M.core1 = true := by
  cases hcore : M.core1
  · simp [check1, hcore] at h
  · rfl

/-- The built initial states are the encodings of the model's, from what the step lemmas read
of the check and `Core₁`. -/
theorem inits_enc1_of (hc : Base1 M T β) (hc1 : M.core1 = true) :
    ∀ t, t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = enc1 M T s := by
  intro t
  constructor
  · intro ht
    exact ⟨stateOf M T β t, stateOf_mem hc hc1 ht, (enc1_stateOf hc hc1 ht).symm⟩
  · rintro ⟨s, hs, rfl⟩
    exact enc1_mem_inits hc hc1 hs

/-- The built initial states are the encodings of the model's. -/
theorem inits_enc1 (h : check1 M T β = true) :
    ∀ t, t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = enc1 M T s :=
  inits_enc1_of (Checked1.of h) (check1_core1 h)

/-- The first half of Lemma I1 of `Core₁`: every initial state satisfies `Inv1`. -/
theorem inits_inv1 (h : check1 M T β = true) : ∀ s ∈ M.inits β, Inv1 M T β.intMax s :=
  fun _ hs => inv_init1 (Checked1.of h) (check1_core1 h) hs

end RdraIsh.Deep

/-! ## The theorem for `Core₁` -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-- The soundness of the local check of `Core₁` (docs/design/lean-deep-compile.md, "Core₁"):
if `check1 M T β` holds, the built system's reachable states are the encodings `enc1` of the
model's reachable states, and from each, the built steps by the action of a name are the
encodings of the model's steps by the action of that name. -/
theorem check1_sound (hc : check1 M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) :=
  reach_enc1 (Checked1.of hc) (inits_enc1 hc) (inits_inv1 hc)

end RdraIsh.Deep
