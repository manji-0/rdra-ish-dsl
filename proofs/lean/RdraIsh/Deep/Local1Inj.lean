import RdraIsh.Deep.Local1Init
import RdraIsh.Deep.LocalInj
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# Lemma E1 for `Core₁`: the encoding `enc1` is injective on the model's reachable states

docs/design/lean-deep-compile.md, "Core₁". `LocalInj.lean`'s argument for `Core₀`: a row's
existence and values are read from its row vars as there (`enc1` leaves them as `enc` has them),
and each owner from the owner var of its key, which holds `encOwner key` of it; `encOwner` is one
to one on the owners `Inv1` allows (a mandatory one is linked).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

/-- `encOwner` encodes no two owners alike, given that a mandatory owner is linked. -/
theorem encOwner_inj {key : Key} {o o' : Option Nat}
    (hm : key.optional = false → o.isSome ∧ o'.isSome) (h : encOwner key o = encOwner key o') :
    o = o' := by
  cases hk : key.optional
  · obtain ⟨h1, h2⟩ := hm hk
    cases o <;> cases o' <;> simp_all [encOwner]
  · cases o <;> cases o' <;> simp_all [encOwner]

/-- Two rows of an entity whose row vars agree at their slot have the same existence and
values (`row_eq`'s argument, on row vars only). -/
theorem row_ev1 {m : Nat} {e : Ent} (hcn : (e.cols.map (·.name)).Nodup' = true) {bi i k : Nat}
    {en : Built.Ent} {xe : Var} (hen : T.ent? bi = some en) (hm : ment M T bi = some i)
    (he : M.ents[i]? = some e) (hxe : T.var? en.exists = some xe) (hxk : xe.kind = .exists bi)
    (hk : k < en.slots) {s s' : State}
    (hs : (encRow T bi e (s.row i k)).isSome) (hs' : (encRow T bi e (s'.row i k)).isSome)
    (hp : (s.row i k).ex = .present → (s.row i k).vals ∈ rowVals T m bi e)
    (hp' : (s'.row i k).ex = .present → (s'.row i k).vals ∈ rowVals T m bi e)
    (hb : (s.row i k).ex ≠ .present → (s.row i k).vals = e.baseVals)
    (hb' : (s'.row i k).ex ≠ .present → (s'.row i k).vals = e.baseVals)
    (hv : ∀ v, RowVar T v → getV (enc M T s) v k = getV (enc M T s') v k) :
    (s.row i k).ex = (s'.row i k).ex ∧ (s.row i k).vals = (s'.row i k).vals := by
  have hex : (s.row i k).ex = (s'.row i k).ex := by
    apply encEx_inj
    rw [← getV_enc_exists hen hm he hxe hxk hk hs, ← getV_enc_exists hen hm he hxe hxk hk hs',
      hv _ ⟨xe, hxe, Or.inl ⟨bi, hxk⟩⟩]
  refine ⟨hex, ?_⟩
  by_cases hpr : (s.row i k).ex = .present
  · have hpr' : (s'.row i k).ex = .present := hex ▸ hpr
    obtain ⟨hl, hmem⟩ := mem_cartesian' (hp hpr)
    obtain ⟨hl', hmem'⟩ := mem_cartesian' (hp' hpr')
    simp only [List.length_map] at hl hl'
    apply List.ext_getElem (hl.trans hl'.symm)
    intro j hj hj'
    have hjc : j < e.cols.length := hl ▸ hj
    have h1 := hmem j hj
    have h2 := hmem' j hj'
    simp only [List.getElem_map] at h1 h2
    cases hcv : colVar T bi e.cols[j].name with
    | none =>
      simp only [hcv, List.mem_singleton] at h1 h2
      rw [h1, h2]
    | some v =>
      obtain ⟨x, b, hx, hxk'⟩ := colVar_spec hcv
      obtain ⟨⟨ex, xs⟩, hy⟩ := Option.isSome_iff_exists.mp hs
      obtain ⟨⟨ex', xs'⟩, hy'⟩ := Option.isSome_iff_exists.mp hs'
      obtain ⟨n, hn, hrv⟩ := rowValue_col hcn hy hjc hj hcv hx en
      obtain ⟨n', hn', hrv'⟩ := rowValue_col hcn hy' hjc hj' hcv hx en
      have hvb : varEnt x = some bi := by simp [varEnt, hxk']
      have := hv v ⟨x, hx, Or.inr ⟨_, _, _, hxk'⟩⟩
      rw [getV_enc hx hvb hen hk, getV_enc hx hvb hen hk] at this
      simp only [hm, he, Option.bind_some, hy, hy', hrv, hrv'] at this
      subst this
      exact encVal_inj hn hn'
  · have hpr' : (s'.row i k).ex ≠ .present := hex ▸ hpr
    rw [hb hpr, hb' hpr']

/-- Two rows of an entity whose owner vars agree at their slot have the same owners, given
an owner per key, a mandatory one linked. -/
theorem owners_eq1 {β : Bounds} (hc : Checked1 M T β) {bi i k : Nat} {en : Built.Ent} {e : Ent}
    (hb : bent M T i = some bi) (hen : T.ent? bi = some en) (hm : ment M T bi = some i)
    (he : M.ents[i]? = some e) (hk : k < en.slots) {s s' : State}
    (hol : (s.row i k).owners.length = e.keys.length)
    (hol' : (s'.row i k).owners.length = e.keys.length)
    (hmand : ∀ ki key, e.keys[ki]? = some key → key.optional = false →
      ((s.row i k).owners.getD ki key.base).isSome)
    (hmand' : ∀ ki key, e.keys[ki]? = some key → key.optional = false →
      ((s'.row i k).owners.getD ki key.base).isSome)
    (h : enc1 M T s = enc1 M T s') : (s.row i k).owners = (s'.row i k).owners := by
  apply List.ext_getElem (hol.trans hol'.symm)
  intro ki h1 h2
  have hkl : ki < e.keys.length := hol ▸ h1
  obtain ⟨key, hkey⟩ : ∃ key, e.keys[ki]? = some key := ⟨_, List.getElem?_eq_getElem hkl⟩
  obtain ⟨pb, ov, x, hpb, hov, hx, -⟩ := initOk1_key hc.init he hb hen (List.mem_of_getElem? hkey)
  obtain ⟨x', hx', hxk⟩ := ownerVar_spec hov
  rw [hx] at hx'; cases hx'
  have hki := keyIdx_of (T := T) hc.core hc.mnames (List.mem_of_getElem? he) hkey hpb
  have hg : ∀ t : State,
      getV (enc1 M T t) ov k = encOwner key ((t.row i k).owners.getD ki key.base) := by
    intro t
    rw [getV_enc1_owner hx hxk hen hk]
    simp [ownerAt, hm, he, hki, hkey]
  have heq := hg s
  rw [h, hg s'] at heq
  have e1 : (s.row i k).owners.getD ki key.base = (s.row i k).owners[ki] := by
    simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h1]
  have e2 : (s'.row i k).owners.getD ki key.base = (s'.row i k).owners[ki] := by
    simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h2]
  rw [e1, e2] at heq
  refine encOwner_inj (fun ho => ⟨?_, ?_⟩) heq.symm
  · rw [← e1]; exact hmand ki key hkey ho
  · rw [← e2]; exact hmand' ki key hkey ho

/-- Lemma E1 of `Core₁`: on states of the model's number of entities satisfying `Inv1`, `enc1`
is injective. -/
theorem enc1_inj {β : Bounds} (hc : Checked1 M T β) {s s' : State}
    (hI : Inv1 M T β.intMax s) (hI' : Inv1 M T β.intMax s')
    (hl : s.length = M.ents.length) (hl' : s'.length = M.ents.length)
    (h : enc1 M T s = enc1 M T s') : s = s' := by
  apply List.ext_getElem (hl.trans hl'.symm)
  intro i hi hi'
  have hiM : i < M.ents.length := hl ▸ hi
  obtain ⟨bi, en, hb, hen⟩ := initOk1_bent hc.init hiM
  have hm := ment_of_bent hc.mnames hb
  have he : M.ents[i]? = some M.ents[i] := List.getElem?_eq_getElem hiM
  obtain ⟨-, hlen, hrows⟩ := hI bi en i _ hen hm he
  obtain ⟨-, hlen', hrows'⟩ := hI' bi en i _ hen hm he
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  have hsi : s[i] = s.rows i := by
    simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hi]
  have hsi' : s'[i] = s'.rows i := by
    simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hi']
  rw [hsi, hsi']
  apply List.ext_getElem (hlen.trans hlen'.symm)
  intro k hk hk'
  rw [rows_getElem hk, rows_getElem hk']
  have hks : k < en.slots := hlen ▸ hk
  obtain ⟨hru, hol, hmand, hs, hp, hbv, -⟩ := hrows _ (row_mem hk)
  obtain ⟨hru', hol', hmand', hs', hp', hbv', -⟩ := hrows' _ (row_mem hk')
  obtain ⟨hex, hvals⟩ := row_ev1 (hc.cnames _ (List.getElem_mem hiM)) hen hm he hxe hxk hks
    hs hs' hp hp' hbv hbv' (fun v hv => by rw [← getV_enc1_row hv, h, getV_enc1_row hv])
  exact row_ext hex hvals (owners_eq1 hc hb hen hm he hks hol hol' hmand hmand' h)
    (hru.trans hru'.symm)

/-- In `Core₁` a reachable state has one row list per model entity. -/
theorem length_reach1 {β : Bounds} (hc : check1 M T β = true) {s : State}
    (h : (M.lts β).Reach s) : s.length = M.ents.length := by
  induction h with
  | init h => exact length_init (check1_core1 hc) h
  | @step s0 l t0 _ hst ih =>
    obtain ⟨a, -, e, -, k, -, -, os, -, r, -, rfl⟩ :=
      (succ_core1_label (Checked1.of hc).core l.act).mp ⟨l, hst, rfl⟩
    simpa [State.put] using ih

/-- The local check of `Core₁` makes `enc1` an isomorphism of the reachable graphs:
`check1_sound`, and `enc1` is one to one on the model's reachable states. -/
theorem check1_iso {β : Bounds} (hc : check1 M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) ∧
    (∀ s s', (M.lts β).Reach s → (M.lts β).Reach s' → enc1 M T s = enc1 M T s' → s = s') :=
  ⟨(check1_sound hc).1, (check1_sound hc).2, fun _ _ hs hs' h =>
    enc1_inj (Checked1.of hc) (inv_reach1 (Checked1.of hc) (inits_inv1 hc) hs)
      (inv_reach1 (Checked1.of hc) (inits_inv1 hc) hs') (length_reach1 hc hs)
      (length_reach1 hc hs') h⟩

end RdraIsh.Deep
