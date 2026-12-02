import RdraIsh.Deep.LocalSound
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The initial states of a model that passes the local check

Part 1 of the theorem of docs/theory/local-check.md, and the first half of Lemma I1: in `Core₀`
the model has one initial state `s₀`, every slot at base values, present iff its entity is
pre-existing; the built system has one initial state, and it is `enc s₀`; and `s₀` satisfies
`Inv`.
-/

namespace RdraIsh.Deep

/-! ## Products of singletons -/

theorem cartesian_single {α β : Type} (g : α → List β) (f : α → β) :
    ∀ (l : List α), (∀ a ∈ l, g a = [f a]) → cartesian (l.map g) = [l.map f]
  | [], _ => rfl
  | a :: l, h => by
    simp only [List.map_cons, cartesian]
    rw [h a (by simp), cartesian_single g f l fun b hb => h b (by simp [hb])]
    rfl

theorem foldr_single {α β : Type} (step : α → List (List β) → List (List β)) (f : α → β) :
    ∀ (l : List α), (∀ a ∈ l, ∀ acc, step a acc = acc.map (f a :: ·)) →
      l.foldr step [[]] = [l.map f]
  | [], _ => rfl
  | a :: l, h => by
    simp only [List.foldr_cons, List.map_cons]
    rw [foldr_single step f l fun b hb => h b (by simp [hb]), h a (by simp)]
    rfl

theorem replicate_eq_map_range {α : Type} (n : Nat) (a : α) :
    List.replicate n a = (List.range n).map fun _ => a := by
  apply List.ext_getElem <;> simp

/-! ## The model's initial state -/

/-- The initial state of a model of `Core₀`: every slot at base values, absent when its entity
is created and present otherwise. -/
def initState (M : Model) (β : Bounds) : State :=
  M.ents.zipIdx.map fun (e, ei) =>
    (List.range (β.slots ei)).map fun _ =>
      ({ ex := if M.created ei then .absent else .present, vals := e.baseVals } : Row)

theorem inits_core0 {M : Model} (h : M.core0 = true) (β : Bounds) :
    M.inits β = [initState M β] := by
  simp only [Model.core0, Bool.and_eq_true, List.all_eq_true, List.isEmpty_iff] at h
  obtain ⟨⟨⟨⟨_, hkeys⟩, hvar⟩, _⟩, _⟩ := h
  simp only [Model.inits, initState]
  apply cartesian_single
  intro ⟨e, ei⟩ hm
  have he : e ∈ M.ents := List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp hm)
  apply cartesian_single
  intro k _
  have hsv : M.startVals ei e = [e.baseVals] := by
    simp only [Model.startVals, Ent.baseVals]
    apply cartesian_single
    intro c hc
    have := hvar e he c hc
    simp only [Option.isNone_iff_eq_none] at this
    simp [this]
  rw [hsv, hkeys e he]
  rfl

/-! ## What `initOk` and `varsOk` give -/

variable {M : Model} {T : TS} {β : Bounds}

/-- The built entity of the model entity of `bi` is `bi`, its names being distinct. -/
theorem bent_of_ment (hn : (T.ents.map (·.name)).Nodup' = true) {bi i : Nat}
    (hm : ment M T bi = some i) : bent M T i = some bi := by
  obtain ⟨en, e, hen, he, hname⟩ := ment_name hm
  simp only [bent, he, Option.bind_some]
  have hb : bi < T.ents.length := (List.getElem?_eq_some_iff.mp hen).1
  have hbe : T.ents[bi] = en := (List.getElem?_eq_some_iff.mp hen).2
  rw [List.findIdx?_eq_some_iff_getElem]
  refine ⟨hb, by simp [hbe, hname], fun j hj hp => ?_⟩
  simp only [beq_iff_eq] at hp
  have := nodup'_inj hn (i := j) (j := bi) (by simp; omega) (by simpa using hb)
    (by simp [hbe, hp, hname])
  omega

/-- A built entity with a var has a model entity (`varsOk`). -/
theorem ment_of_var (hvo : varsOk M T = true) {v bi : Nat} {x : Var} {en : Built.Ent}
    (hx : T.var? v = some x) (hb : varEnt x = some bi) (hen : T.ent? bi = some en) :
    ∃ i, ment M T bi = some i := by
  simp only [varsOk, List.all_eq_true] at hvo
  have h := hvo x (List.mem_of_getElem? hx)
  have hfind : (M.ents.find? (·.name == en.name)).isSome = true := by
    cases hk : x.kind with
    | «exists» e =>
      simp only [varEnt, hk, Option.some.injEq] at hb; subst hb
      simpa [hk, hen] using h
    | column e n b' =>
      simp only [varEnt, hk, Option.some.injEq] at hb; subst hb
      simp only [hk, hen, Option.bind_some] at h
      cases hf : M.ents.find? (·.name == en.name) with
      | none => simp [hf] at h
      | some _ => rfl
    | _ => simp [varEnt, hk] at hb
  have hidx : (M.ents.findIdx? (·.name == en.name)).isSome = true := by
    rw [List.findIdx?_isSome, List.any_eq_true]
    exact List.find?_isSome.mp hfind
  obtain ⟨i, hi⟩ := Option.isSome_iff_exists.mp hidx
  exact ⟨i, by simp [ment, hen, hi]⟩

/-- `initOk` at a model entity `i` of built entity `bi`. -/
theorem initOk_ent (h : initOk M T β = true) {i bi : Nat} {e : Ent} {en : Built.Ent}
    (he : M.ents[i]? = some e) (hb : bent M T i = some bi) (hen : T.ent? bi = some en) :
    en.slots = β.slots i ∧ en.pre = !M.created i ∧ e.baseVals ∈ rowVals T β.intMax bi e ∧
      ∀ c ∈ e.cols, ∀ v, colVar T bi c.name = some v →
        ∃ x, T.var? v = some x ∧ encVal x.dom c.base = some x.base := by
  simp only [initOk, Bool.and_eq_true, List.all_eq_true] at h
  have hi := h.2 (e, i) (List.mem_zipIdx_iff_getElem?.mpr he)
  simp only [hb, hen, Option.bind_some, Option.map_some, Bool.and_eq_true, beq_iff_eq,
    List.contains_eq_mem, decide_eq_true_eq, List.all_eq_true] at hi
  obtain ⟨⟨⟨⟨hs, hp⟩, -⟩, hr⟩, hc⟩ := hi
  refine ⟨hs, hp, hr, fun c hcm v hv => ?_⟩
  have := hc c hcm
  rw [hv] at this
  simp only at this
  cases hx : T.var? v with
  | none => simp [hx] at this
  | some x => exact ⟨x, rfl, by simpa [hx] using this⟩

theorem initOk_start (h : initOk M T β = true) {v : Nat} {x : Var} (hx : T.var? v = some x) :
    x.start = .base := by
  simp only [initOk, Bool.and_eq_true, List.all_eq_true, beq_iff_eq] at h
  exact h.1.2 x (List.mem_of_getElem? hx)

/-! ## The encoding of a base row -/

theorem filterMapM_base {bi : Nat} :
    ∀ (cs : List Col), (∀ c ∈ cs, ∀ v, colVar T bi c.name = some v →
        ∃ x, T.var? v = some x ∧ encVal x.dom c.base = some x.base) →
      ∃ xs, (cs.zip (cs.map Col.base)).filterMapM (fun p =>
          match colVar T bi p.1.name with
          | none => pure none
          | some var => do
            let d ← (T.var? var).map (·.dom)
            let n ← encVal d p.2
            pure (some (var, n))) = some xs ∧
        ∀ p ∈ xs, ∃ x, T.var? p.1 = some x ∧ p.2 = x.base
  | [], _ => ⟨[], by simp [List.filterMapM, List.filterMapM.loop], by simp⟩
  | c :: cs, h => by
    obtain ⟨xs, hxs, hp⟩ := filterMapM_base cs fun c' hc' => h c' (by simp [hc'])
    simp only [List.map_cons, List.zip_cons_cons, List.filterMapM_cons]
    rw [hxs]
    cases hcv : colVar T bi c.name with
    | none =>
      exact ⟨xs, by simp [hcv], hp⟩
    | some v =>
      obtain ⟨x, hx, hen⟩ := h c (by simp) v hcv
      refine ⟨(v, x.base) :: xs, ?_, ?_⟩
      · simp only [hcv, hx, Option.map_some]
        simp only [bind, Option.bind, hen, pure]
      · intro p hp'
        simp only [List.mem_cons] at hp'
        rcases hp' with rfl | hp'
        · exact ⟨x, hx, rfl⟩
        · exact hp p hp'

/-- A row at base values has an encoding, which gives each column var its base. -/
theorem encRow_base {bi : Nat} {e : Ent}
    (hc : ∀ c ∈ e.cols, ∀ v, colVar T bi c.name = some v →
      ∃ x, T.var? v = some x ∧ encVal x.dom c.base = some x.base) (ex : Ex) :
    ∃ xs, encRow T bi e { ex, vals := e.baseVals } = some (encEx ex, xs) ∧
      ∀ p ∈ xs, ∃ x, T.var? p.1 = some x ∧ p.2 = x.base := by
  obtain ⟨xs, hxs, hp⟩ := filterMapM_base e.cols hc
  refine ⟨xs, ?_, hp⟩
  show (do
      let vals ← (e.cols.zip (e.cols.map Col.base)).filterMapM (fun p =>
          match colVar T bi p.1.name with
          | none => pure none
          | some var => do
            let d ← (T.var? var).map (·.dom)
            let n ← encVal d p.2
            pure (some (var, n)))
      pure (encEx ex, vals)) = some (encEx ex, xs)
  rw [hxs]
  rfl

/-! ## The built initial state -/

/-- The column of var `v` (record `x`) in the built initial state when every var starts at
base: the existence of an entity present on every slot iff the entity is pre-existing, every
other var of an entity at base on every slot. -/
def initCol (T : TS) (x : Var) (v : Nat) : List Nat :=
  match varEnt x with
  | some bi =>
    match T.ent? bi with
    | some en =>
      if v = en.exists then (List.range en.slots).map fun _ => if en.pre then 1 else 0
      else (List.range en.slots).map fun _ => x.base
    | none => [x.base]
  | none => [x.base]

theorem tsInits (hstart : ∀ v x, T.var? v = some x → x.start = .base)
    (hkind : ∀ v x, T.var? v = some x → (varEnt x).isSome) :
    T.inits = [T.vars.zipIdx.map fun (x, v) => initCol T x v] := by
  simp only [TS.inits]
  apply foldr_single
  intro ⟨x, v⟩ hm acc
  have hx : T.var? v = some x := List.mem_zipIdx_iff_getElem?.mp hm
  have hs := hstart v x hx
  have hk := hkind v x hx
  simp only [initCol]
  cases hkx : x.kind with
  | «exists» e =>
    simp only [varEnt, hkx, Option.bind_some]
    cases hen : T.ent? e with
    | none => simp
    | some en =>
      by_cases hv : v = en.exists
      · simp [hv, replicate_eq_map_range]
      · have hv' : (v == en.exists) = false := by simpa using hv
        simp only [hv', hv, Bool.false_eq_true, ↓reduceIte]
        cases hp : en.pre
        · simp [replicate_eq_map_range]
        · rw [foldr_single _ (fun _ => x.base) _ (fun k _ acc => by simp [TS.startVals, hx, hs])]
          simp
  | column e n b =>
    simp only [varEnt, hkx, Option.bind_some]
    cases hen : T.ent? e with
    | none => simp
    | some en =>
      by_cases hv : v = en.exists
      · simp [hv, replicate_eq_map_range]
      · have hv' : (v == en.exists) = false := by simpa using hv
        simp only [hv', hv, Bool.false_eq_true, ↓reduceIte]
        cases hp : en.pre
        · simp [replicate_eq_map_range]
        · rw [foldr_single _ (fun _ => x.base) _ (fun k _ acc => by simp [TS.startVals, hx, hs])]
          simp
  | _ => simp [varEnt, hkx] at hk

theorem varEnt_of_varsOk (hvo : varsOk M T = true) {v : Nat} {x : Var}
    (hx : T.var? v = some x) : (varEnt x).isSome := by
  simp only [varsOk, List.all_eq_true] at hvo
  have h := hvo x (List.mem_of_getElem? hx)
  cases hk : x.kind <;> simp_all [varEnt]

/-! ## The two agree -/

theorem foldl_const (v c : Nat) :
    ∀ (xs : List (Nat × Nat)), (∀ p ∈ xs, p.1 = v → p.2 = c) →
      xs.foldl (fun acc (w, y) => if w = v then some y else acc) (some c) = some c
  | [], _ => rfl
  | p :: ps, h => by
    simp only [List.foldl_cons]
    have hp := h p (by simp)
    have : (if p.1 = v then some p.2 else some c) = some c := by
      by_cases hv : p.1 = v
      · simp [hv, hp hv]
      · simp [hv]
    rw [this]
    exact foldl_const v c ps fun q hq => h q (by simp [hq])

theorem initState_rows {i : Nat} {e : Ent} (he : M.ents[i]? = some e) :
    (initState M β).rows i = (List.range (β.slots i)).map fun _ =>
      ({ ex := if M.created i then .absent else .present, vals := e.baseVals } : Row) := by
  simp [initState, State.rows, List.getElem?_zipIdx, he]

theorem initState_row {i k : Nat} {e : Ent} (he : M.ents[i]? = some e) (hk : k < β.slots i) :
    (initState M β).row i k =
      { ex := if M.created i then .absent else .present, vals := e.baseVals } := by
  simp [State.row, initState_rows he, hk]

theorem initCol_enc (hn : (T.ents.map (·.name)).Nodup' = true) (hvo : varsOk M T = true)
    (hio : initOk M T β = true) (hEO : entsOk T = true) {v : Nat} {x : Var}
    (hx : T.var? v = some x) :
    initCol T x v =
      match varEnt x with
      | some bi =>
        match T.ent? bi with
        | some en => (List.range en.slots).map fun k =>
            match (ment M T bi).bind fun i => (M.ents[i]?).bind fun e =>
                encRow T bi e ((initState M β).row i k) with
            | some (ex, xs) => rowValue en x v ex xs
            | none => x.base
        | none => [x.base]
      | none => [x.base] := by
  simp only [initCol]
  cases hb : varEnt x with
  | none => rfl
  | some bi =>
    cases hen : T.ent? bi with
    | none => simp only [hen]
    | some en =>
      simp only [hen]
      obtain ⟨i, hm⟩ := ment_of_var hvo hx hb hen
      obtain ⟨en', e, hen', he, -⟩ := ment_name hm
      rw [hen] at hen'; cases hen'
      obtain ⟨hslots, hpre, -, hcols⟩ := initOk_ent hio he (bent_of_ment hn hm) hen
      have hrow := fun k (hk : k ∈ List.range en.slots) =>
        initState_row (β := β) he (hslots ▸ List.mem_range.mp hk)
      obtain ⟨xs, hxs, hp⟩ := encRow_base hcols (if M.created i then .absent else .present)
      simp only [hm, he, Option.bind_some]
      by_cases hv : v = en.exists
      · rw [if_pos hv]
        apply List.map_congr_left
        intro k hk
        rw [hrow k hk, hxs]
        simp only
        simp only [entsOk, List.all_eq_true, Bool.and_eq_true] at hEO
        obtain ⟨hex, -⟩ := hEO (en, bi) (List.mem_zipIdx_iff_getElem?.mpr hen)
        simp only [Option.any_eq_true, beq_iff_eq] at hex
        obtain ⟨y, hy, hyk⟩ := hex
        simp only [rowValue, if_pos hv]
        rw [foldl_skip]
        · simp only [Option.getD_some, hpre]
          cases M.created i <;> rfl
        · intro q hq hqv
          obtain ⟨c, -, hc⟩ := (encRow_spec hxs).2 q hq
          obtain ⟨z, b', hz, hzk⟩ := colVar_spec hc
          rw [hqv, hv, hy] at hz
          cases hz
          rw [hyk] at hzk
          cases hzk
      · rw [if_neg hv]
        apply List.map_congr_left
        intro k hk
        rw [hrow k hk, hxs]
        simp only [rowValue, if_neg hv]
        rw [foldl_const]
        · rfl
        · intro q hq hqv
          obtain ⟨z, hz, hq2⟩ := hp q hq
          rw [hqv, hx] at hz
          cases hz
          exact hq2

/-- The first half of Lemma I1: the initial state satisfies `Inv`. -/
theorem inv_initState (hn : (T.ents.map (·.name)).Nodup' = true) (hio : initOk M T β = true) :
    Inv M T β.intMax (initState M β) := by
  intro bi en i e hen hm he
  have hb := bent_of_ment hn hm
  obtain ⟨hslots, -, hbase, hcols⟩ := initOk_ent hio he hb hen
  have hi : i < M.ents.length := (List.getElem?_eq_some_iff.mp he).1
  refine ⟨by simpa [initState] using hi, by simp [initState_rows he, hslots], ?_⟩
  intro r hr
  rw [initState_rows he] at hr
  obtain ⟨_, -, rfl⟩ := List.mem_map.mp hr
  obtain ⟨xs, hxs, -⟩ := encRow_base hcols (if M.created i then .absent else .present)
  exact ⟨rfl, rfl, by simp [hxs], fun _ => hbase, fun _ => rfl⟩

/-- Part 1 of the theorem of docs/theory/local-check.md, with the first half of Lemma I1: a
model that passes the check has one initial state, the built system's one initial state is
its encoding, and it satisfies `Inv`. -/
theorem inits_sound (hc : check M T β = true) :
    M.inits β = [initState M β] ∧ T.inits = [enc M T (initState M β)] ∧
      Inv M T β.intMax (initState M β) := by
  simp only [check, Bool.and_eq_true] at hc
  obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨⟨h0, -⟩, hno⟩, -⟩, hEO⟩, hio⟩, hvo⟩, -⟩, -⟩, -⟩, -⟩ := hc
  simp only [namesOk, Bool.and_eq_true] at hno
  have hn := hno.1.1.1
  refine ⟨inits_core0 h0 β, ?_, inv_initState hn hio⟩
  rw [tsInits (fun _ _ hx => initOk_start hio hx) (fun _ _ hx => varEnt_of_varsOk hvo hx)]
  congr 1
  simp only [enc]
  apply List.map_congr_left
  intro ⟨x, v⟩ hm
  exact initCol_enc hn hvo hio hEO (List.mem_zipIdx_iff_getElem?.mp hm)

/-- The built initial states are the encodings of the model's. -/
theorem inits_enc (hc : check M T β = true) : T.inits = (M.inits β).map (enc M T) := by
  obtain ⟨h1, h2, -⟩ := inits_sound hc
  rw [h1, h2]
  rfl

/-- Every initial state of the model satisfies `Inv`. -/
theorem inits_inv (hc : check M T β = true) : ∀ s ∈ M.inits β, Inv M T β.intMax s := by
  obtain ⟨h1, -, h3⟩ := inits_sound hc
  intro s hs
  rw [h1, List.mem_singleton] at hs
  exact hs ▸ h3

end RdraIsh.Deep

/-! ## The theorem -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-- The soundness of the local check (docs/theory/local-check.md, "The theorem"): if
`check M T β` holds, the built system's reachable states are the encodings of the model's
reachable states, and from each, the built steps by the action of a name are the encodings of
the model's steps by the action of that name. -/
theorem check_sound (hc : check M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc M T t0) :=
  reach_enc (Checked.of hc)
    (fun t => by
      rw [inits_enc hc, List.mem_map]
      exact ⟨fun ⟨s, hs, h⟩ => ⟨s, hs, h.symm⟩, fun ⟨s, hs, h⟩ => ⟨s, hs, h.symm⟩⟩)
    (inits_inv hc)

end RdraIsh.Deep
