import RdraIsh.Deep.LocalInit
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# Lemma E1: the encoding is injective on the model's reachable states

docs/theory/local-check.md, "The encoding": two states of a model that passes the local check,
each satisfying `Inv` and of the model's number of entities, with the same encoding are the
same state. With `check_sound` it makes `enc` a bijection between the reachable states of the
model and of the built system.
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

theorem encEx_inj {a b : Ex} (h : encEx a = encEx b) : a = b := by
  cases a <;> cases b <;> simp_all [encEx]

theorem idxOf?_inj {l : List String} {a b : String} {n : Nat}
    (ha : l.idxOf? a = some n) (hb : l.idxOf? b = some n) : a = b := by
  simp only [List.idxOf?, List.findIdx?_eq_some_iff_getElem, beq_iff_eq] at ha hb
  obtain ⟨_, ha, -⟩ := ha
  obtain ⟨_, hb, -⟩ := hb
  exact ha.symm.trans hb

/-- A built domain encodes no two values alike. -/
theorem encVal_inj {d : Dom} {v w : Val} {n : Nat}
    (hv : encVal d v = some n) (hw : encVal d w = some n) : v = w := by
  cases d <;> cases v <;> cases w <;> simp only [encVal, reduceCtorEq, Option.some.injEq,
    Option.map_eq_some_iff] at hv hw
  all_goals first
    | rfl
    | omega
    | (obtain ⟨a, -, rfl⟩ := hw; omega)
    | (obtain ⟨a, -, rfl⟩ := hv; omega)
    | (congr 1; exact idxOf?_inj hv hw)
    | (obtain ⟨a, ha, rfl⟩ := hv; obtain ⟨b, hb, hab⟩ := hw
       obtain rfl : a = b := by omega
       congr 1; exact idxOf?_inj ha hb)
    | (split at hv <;> split at hw <;> (try simp_all) <;> omega)
    | (split at hv <;> (try simp_all) <;> omega)
    | (split at hw <;> (try simp_all) <;> omega)

theorem filterMapM_some {α β : Type} {f : α → Option (Option β)} :
    ∀ {l : List α} {ys : List β}, l.filterMapM f = some ys → ∀ a ∈ l,
      ∃ o, f a = some o ∧ ∀ b, o = some b → b ∈ ys
  | [], _, _, a, ha => by simp at ha
  | x :: l, ys, h, a, ha => by
    rw [List.filterMapM_cons] at h
    cases hfx : f x with
    | none => simp [hfx] at h
    | some o =>
      cases o with
      | none =>
        simp only [hfx, Option.bind_eq_bind, Option.bind_some] at h
        rcases List.mem_cons.mp ha with rfl | ha
        · exact ⟨none, hfx, fun _ h => by cases h⟩
        · exact filterMapM_some h a ha
      | some b =>
        simp only [hfx, Option.bind_eq_bind, Option.bind_some, Option.bind_eq_some_iff,
          Option.pure_def, Option.some.injEq] at h
        obtain ⟨rest, hrest, rfl⟩ := h
        rcases List.mem_cons.mp ha with rfl | ha
        · exact ⟨some b, hfx, fun b' h => by cases h; exact List.mem_cons_self ..⟩
        · obtain ⟨o, ho, hin⟩ := filterMapM_some hrest a ha
          exact ⟨o, ho, fun b' h => List.mem_cons_of_mem _ (hin b' h)⟩

theorem foldl_val (v n : Nat) :
    ∀ (xs : List (Nat × Nat)) (acc : Option Nat), (∀ p ∈ xs, p.1 = v → p.2 = n) →
      (v, n) ∈ xs ∨ acc = some n →
      xs.foldl (fun acc (w, y) => if w = v then some y else acc) acc = some n
  | [], acc, _, h => by simpa using h
  | (w, y) :: ps, acc, hall, h => by
    simp only [List.foldl_cons]
    apply foldl_val v n ps _ (fun p hp => hall p (List.mem_cons_of_mem _ hp))
    by_cases hw : w = v
    · subst hw
      have := hall (w, y) (List.mem_cons_self ..) rfl
      simp only at this
      right; rw [if_pos rfl, this]
    · rw [if_neg hw]
      rcases h with h | h
      · rcases List.mem_cons.mp h with h | h
        · cases h; exact absurd rfl hw
        · exact Or.inl h
      · exact Or.inr h

/-- The column var of column `j` of a row's entity holds, in the row's encoding, the encoding
of the row's value of that column. -/
theorem rowValue_col {bi : Nat} {e : Ent} {r : Row} {ex : Nat} {xs : List (Nat × Nat)}
    (hcn : (e.cols.map (·.name)).Nodup' = true) (hy : encRow T bi e r = some (ex, xs))
    {j : Nat} (hj : j < e.cols.length) (hjr : j < r.vals.length) {v : Nat}
    (hcv : colVar T bi e.cols[j].name = some v) {x : Var} (hx : T.var? v = some x)
    (en : Built.Ent) :
    ∃ n, encVal x.dom r.vals[j] = some n ∧ rowValue en x v ex xs = n := by
  simp only [encRow, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def,
    Option.some.injEq, Prod.mk.injEq] at hy
  obtain ⟨vals, hvals, rfl, rfl⟩ := hy
  have hjz : j < (e.cols.zip r.vals).length := by simp; omega
  have hmem : (e.cols[j], r.vals[j]) ∈ e.cols.zip r.vals := by
    rw [List.mem_iff_getElem]; exact ⟨j, hjz, by simp⟩
  obtain ⟨o, ho, hin⟩ := filterMapM_some hvals _ hmem
  simp only [hcv, hx, Option.map_some, Option.bind_some] at ho
  cases hn : encVal x.dom r.vals[j] with
  | none => simp [hn] at ho
  | some n =>
    simp only [hn, Option.bind_some, Option.pure_def, Option.some.injEq] at ho
    subst ho
    refine ⟨n, rfl, ?_⟩
    have huniq : ∀ p ∈ vals, p.1 = v → p.2 = n := by
      intro p hp hpv
      obtain ⟨⟨c, w⟩, hcw, hf⟩ := mem_filterMapM hvals p hp
      obtain ⟨j', hj', hj'e⟩ := List.mem_iff_getElem.mp hcw
      simp only [List.getElem_zip, Prod.mk.injEq] at hj'e
      obtain ⟨hcj, hwj⟩ := hj'e
      simp only at hf
      cases hc' : colVar T bi c.name with
      | none => simp [hc'] at hf
      | some v' =>
        cases hx' : T.var? v' with
        | none => simp [hc', hx'] at hf
        | some x' =>
          cases hn' : encVal x'.dom w with
          | none => simp [hc', hx', hn'] at hf
          | some n' =>
            simp only [hc', hx', hn', Option.map_some, Option.bind_some,
              Option.some.injEq] at hf
            subst hf
            simp only at hpv
            subst hpv
            obtain ⟨y, b, hy, hyk⟩ := colVar_spec hcv
            obtain ⟨y', b', hy', hyk'⟩ := colVar_spec hc'
            rw [hy] at hy'; cases hy'
            rw [hyk] at hyk'
            simp only [VKind.column.injEq] at hyk'
            have hj'l : j' < e.cols.length := by simp at hj'; omega
            have hjj : j' = j := by
              apply nodup'_inj hcn (by simpa using hj'l) (by simpa using hj)
              simp only [List.getElem_map, hcj, hyk'.2.1]
            subst hjj
            rw [hx] at hx'; cases hx'
            rw [← hwj, hn] at hn'; cases hn'
            rfl
    simp only [rowValue]
    rw [foldl_val v n vals _ huniq (Or.inl (hin _ rfl))]
    rfl

theorem mem_cartesian' {α : Type} : ∀ {ls : List (List α)} {l : List α}, l ∈ cartesian ls →
    ∃ h : l.length = ls.length, ∀ j (hj : j < l.length), l[j] ∈ ls[j]'(h ▸ hj)
  | [], l, hl => by
    simp only [cartesian, List.mem_singleton] at hl
    subst hl
    exact ⟨rfl, fun j hj => by simp at hj⟩
  | xs :: rest, l, hl => by
    simp only [cartesian, List.mem_flatMap, List.mem_map] at hl
    obtain ⟨x, hx, l', hl', rfl⟩ := hl
    obtain ⟨hlen, hmem⟩ := mem_cartesian' hl'
    refine ⟨by simp [hlen], fun j hj => ?_⟩
    cases j with
    | zero => simpa using hx
    | succ j => simpa using hmem j (by simpa using hj)

/-- `initOk` gives every model entity a built entity. -/
theorem initOk_bent {β : Bounds} (h : initOk M T β = true) {i : Nat} (hi : i < M.ents.length) :
    ∃ bi en, bent M T i = some bi ∧ T.ent? bi = some en := by
  simp only [initOk, Bool.and_eq_true, List.all_eq_true] at h
  have := h.2 (M.ents[i], i) (List.mem_zipIdx_iff_getElem?.mpr (List.getElem?_eq_getElem hi))
  cases hb : bent M T i with
  | none => simp [hb] at this
  | some bi =>
    cases hen : T.ent? bi with
    | none => simp [hb, hen] at this
    | some en => exact ⟨bi, en, rfl, hen⟩

theorem row_ext {r r' : Row} (h1 : r.ex = r'.ex) (h2 : r.vals = r'.vals)
    (h3 : r.owners = r'.owners) (h4 : r.runs = r'.runs) : r = r' := by
  obtain ⟨_, _, _, _⟩ := r
  obtain ⟨_, _, _, _⟩ := r'
  simp_all

/-- What `Inv` says of one row. -/
def RowInv (T : TS) (m bi : Nat) (e : Ent) (r : Row) : Prop :=
  r.owners = [] ∧ r.runs = [] ∧ (encRow T bi e r).isSome ∧
    (r.ex = .present → r.vals ∈ rowVals T m bi e) ∧ (r.ex ≠ .present → r.vals = e.baseVals)

/-- Two rows of an entity satisfying `Inv` whose encodings agree at their slot are equal. -/
theorem row_eq {m : Nat} {e : Ent} (hcn : (e.cols.map (·.name)).Nodup' = true) {bi i k : Nat}
    {en : Built.Ent} {xe : Var} (hen : T.ent? bi = some en) (hm : ment M T bi = some i)
    (he : M.ents[i]? = some e) (hxe : T.var? en.exists = some xe) (hxk : xe.kind = .exists bi)
    (hk : k < en.slots) {s s' : State} (hr : RowInv T m bi e (s.row i k))
    (hr' : RowInv T m bi e (s'.row i k))
    (hv : ∀ v, getV (enc M T s) v k = getV (enc M T s') v k) : s.row i k = s'.row i k := by
  obtain ⟨ho, hru, hs, hp, hb⟩ := hr
  obtain ⟨ho', hru', hs', hp', hb'⟩ := hr'
  have hex : (s.row i k).ex = (s'.row i k).ex := by
    apply encEx_inj
    rw [← getV_enc_exists hen hm he hxe hxk hk hs, ← getV_enc_exists hen hm he hxe hxk hk hs',
      hv]
  refine row_ext hex ?_ (ho.trans ho'.symm) (hru.trans hru'.symm)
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
      have := hv v
      rw [getV_enc hx hvb hen hk, getV_enc hx hvb hen hk] at this
      simp only [hm, he, Option.bind_some, hy, hy', hrv, hrv'] at this
      subst this
      exact encVal_inj hn hn'
  · have hpr' : (s'.row i k).ex ≠ .present := hex ▸ hpr
    rw [hb hpr, hb' hpr']

theorem rows_getElem {s : State} {i k : Nat} (h : k < (s.rows i).length) :
    (s.rows i)[k] = s.row i k := by
  simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h]

/-- Lemma E1: on states of the model's number of entities satisfying `Inv`, `enc` is
injective. -/
theorem enc_inj {β : Bounds} (hc : Checked M T β) {s s' : State}
    (hI : Inv M T β.intMax s) (hI' : Inv M T β.intMax s')
    (hl : s.length = M.ents.length) (hl' : s'.length = M.ents.length)
    (h : enc M T s = enc M T s') : s = s' := by
  apply List.ext_getElem (hl.trans hl'.symm)
  intro i hi hi'
  have hiM : i < M.ents.length := hl ▸ hi
  obtain ⟨bi, en, hb, hen⟩ := initOk_bent hc.init hiM
  have hm := ment_of_bent hc.mnames hb
  have he : M.ents[i]? = some M.ents[i] := List.getElem?_eq_getElem hiM
  obtain ⟨-, hlen, hrows⟩ := hI bi en i _ hen hm he
  obtain ⟨-, hlen', hrows'⟩ := hI' bi en i _ hen hm he
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  have hsi : s[i] = s.rows i := by simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hi]
  have hsi' : s'[i] = s'.rows i := by simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hi']
  rw [hsi, hsi']
  apply List.ext_getElem (hlen.trans hlen'.symm)
  intro k hk hk'
  rw [rows_getElem hk, rows_getElem hk']
  exact row_eq (hc.cnames _ (List.getElem_mem hiM)) hen hm he hxe hxk (hlen ▸ hk)
    (hrows _ (row_mem hk)) (hrows' _ (row_mem hk')) (fun v => by rw [h])

theorem length_reach {β : Bounds} (hc : check M T β = true) {s : State}
    (h : (M.lts β).Reach s) : s.length = M.ents.length := by
  induction h with
  | init h =>
    change _ ∈ M.inits β at h
    rw [(inits_sound hc).1, List.mem_singleton] at h
    subst h
    simp [initState]
  | step _ hst ih =>
    obtain ⟨a, -, e, -, k, -, r, -, rfl⟩ := (succ_core0 (Checked.of hc).core).mp ⟨_, hst⟩
    simpa [State.put] using ih

/-- The local check makes `enc` an isomorphism of the reachable graphs (docs/theory/local-check.md,
"The theorem"): `check_sound`, and `enc` is one to one on the model's reachable states. -/
theorem check_iso {β : Bounds} (hc : check M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc M T t0) ∧
    (∀ s s', (M.lts β).Reach s → (M.lts β).Reach s' → enc M T s = enc M T s' → s = s') :=
  ⟨(check_sound hc).1, (check_sound hc).2, fun _ _ hs hs' h =>
    enc_inj (Checked.of hc) (inv_reach (Checked.of hc) (inits_inv hc) hs)
      (inv_reach (Checked.of hc) (inits_inv hc) hs') (length_reach hc hs) (length_reach hc hs') h⟩

end RdraIsh.Deep
