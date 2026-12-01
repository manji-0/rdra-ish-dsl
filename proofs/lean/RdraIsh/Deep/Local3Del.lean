import RdraIsh.Deep.Local3Step
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The effects of an action that deletes one row and writes another

docs/design/lean-deep-compile.md, "Core₃". A built action whose effects split in a group that
only deletes the parent's row and a group that writes other vars without deleting: its
successors are the delete's, then the other group's from it (`effects_split_del`), since a
delete writes only the vars of its row's entity (`delStep_applyPick`, `getV_delStep_ne`).
-/

namespace RdraIsh.Deep

variable {T : TS}

/-! ## A delete commutes with writes of other vars -/

/-- The vars a delete of a row of built entity `en` writes. -/
def delVars (en : Built.Ent) : List Nat := en.exists :: en.columns

theorem foldl_setV_applyPick {k : Nat} {f : Nat → Nat} :
    ∀ (cols : List Nat) (L : List (Nat × Nat × Nat)) (t : Built.State),
      (∀ e ∈ L, e.1 ∉ cols) →
      cols.foldl (fun t v => setV t v k (f v)) (TS.applyPick t L) =
        TS.applyPick (cols.foldl (fun t v => setV t v k (f v)) t) L
  | [], _, _, _ => rfl
  | v :: cols, L, t, h => by
    simp only [List.foldl_cons]
    rw [← setV_applyPick L t fun e he hev => h e he (by rw [hev]; exact List.mem_cons_self ..)]
    exact foldl_setV_applyPick cols L _ fun e he hc => h e he (List.mem_cons_of_mem _ hc)

theorem getV_foldl_setV_ne {k j v : Nat} {f : Nat → Nat} :
    ∀ (cols : List Nat) (t : Built.State), v ∉ cols →
      getV (cols.foldl (fun t w => setV t w k (f w)) t) v j = getV t v j
  | [], _, _ => rfl
  | w :: cols, t, h => by
    simp only [List.foldl_cons]
    rw [getV_foldl_setV_ne cols _ fun hc => h (List.mem_cons_of_mem _ hc)]
    exact getV_setV_ne (Or.inl fun hw : w = v => h (hw ▸ List.mem_cons_self ..))

theorem delStep_applyPick {b : Action} {bd : List Nat} {p : Nat} {L : List (Nat × Nat × Nat)}
    (h : ∀ en, T.ent? (b.params.getD p ⟨0, .existing⟩).ent = some en → ∀ e ∈ L, e.1 ∉ delVars en)
    (t : Built.State) :
    T.delStep b bd (TS.applyPick t L) p = TS.applyPick (T.delStep b bd t p) L := by
  unfold TS.delStep
  split
  · rename_i en hen
    have h' := h en hen
    dsimp only
    rw [foldl_setV_applyPick _ L t fun e he hc => h' e he (List.mem_cons_of_mem _ hc),
      setV_applyPick L _ fun e he hev => h' e he (by rw [hev]; exact List.mem_cons_self ..)]
  · rfl

theorem getV_delStep_ne {b : Action} {bd : List Nat} {p v : Nat}
    (h : ∀ en, T.ent? (b.params.getD p ⟨0, .existing⟩).ent = some en → v ∉ delVars en)
    (t : Built.State) (k : Nat) : getV (T.delStep b bd t p) v k = getV t v k := by
  unfold TS.delStep
  split
  · rename_i en hen
    have h' := h en hen
    dsimp only
    rw [getV_setV_ne (Or.inl fun hv : en.exists = v => h' (hv ▸ List.mem_cons_self ..)),
      getV_foldl_setV_ne _ _ fun hc => h' (List.mem_cons_of_mem _ hc)]
  · rfl

/-! ## The effects with deletes -/

/-- The params an effect deletes. -/
def delP : Built.Eff → List Nat
  | .delete p => [p]
  | _ => []

theorem fold_all {a : Action} {b : List Nat} (s : Built.State) :
    ∀ (xs : List Built.Eff) (t : Built.State) (del : List Nat) (ch : List (Nat × Nat × List Nat)),
      xs.foldl (T.effStep a b s) (t, del, ch) =
        (TS.applyPick t (xs.flatMap (effW T a b s)), del ++ xs.flatMap delP,
          ch ++ xs.flatMap (effC s b))
  | [], t, del, ch => by simp [TS.applyPick]
  | x :: xs, t, del, ch => by
    simp only [List.foldl_cons, List.flatMap_cons, applyPick_append]
    cases x with
    | delete p =>
      simp only [TS.effStep, effW, effC, delP]
      rw [fold_all s xs]
      simp [TS.applyPick]
    | _ =>
      rw [effStep_canon s t del ch _ rfl, fold_all s xs]
      simp [delP]

theorem flatMap_filter_nil {α β : Type} (P : α → Bool) (f : α → List β) :
    ∀ (xs : List α), (∀ x ∈ xs, P x = true → f x = []) →
      xs.flatMap f = (xs.filter fun x => !P x).flatMap f
  | [], _ => rfl
  | x :: xs, h => by
    simp only [List.flatMap_cons, List.filter_cons]
    rw [flatMap_filter_nil P f xs fun y hy => h y (List.mem_cons_of_mem _ hy)]
    cases hp : P x
    · simp
    · simp [h x (List.mem_cons_self ..) hp]

/-- What splitting off the delete of the parent's row asks: the first group only deletes param
`pm`, whose entity's vars `q` holds of; the second does not delete, writes and chooses the
other vars on other params, and reads only those. -/
structure SplitDel (T : TS) (b : Action) (bd : List Nat) (S : Built.State) (P : Built.Eff → Bool)
    (q : Nat → Bool) (pm : Nat) : Prop where
  delA : ∀ x ∈ b.effects, P x = true → x = .delete pm
  delC : ∀ x ∈ b.effects, P x = false → isDelete x = false
  vars : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en → ∀ v ∈ delVars en, q v = true
  writes : ∀ x ∈ b.effects, P x = false → ∀ w ∈ effW T b bd S x, q w.1 = false
  choices : ∀ x ∈ b.effects, P x = false → ∀ c ∈ effC S bd x, q c.1 = false ∧ c.2.1 ≠ pm
  reads : ∀ x ∈ b.effects, P x = false → ∀ v ∈ effReads x, q v = false

/-- The deletes of param `pm`, applied. -/
def delAll (T : TS) (b : Action) (bd : List Nat) (n pm : Nat) (t : Built.State) : Built.State :=
  (List.replicate n pm).foldl (T.delStep b bd) t

theorem delAll_applyPick {b : Action} {bd : List Nat} {pm : Nat} {L : List (Nat × Nat × Nat)}
    (h : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en → ∀ e ∈ L, e.1 ∉ delVars en) :
    ∀ (n : Nat) (t : Built.State),
      delAll T b bd n pm (TS.applyPick t L) = TS.applyPick (delAll T b bd n pm t) L
  | 0, _ => rfl
  | n + 1, t => by
    simp only [delAll, List.replicate_succ, List.foldl_cons]
    rw [delStep_applyPick h]
    exact delAll_applyPick h n _

theorem getV_delAll_ne {b : Action} {bd : List Nat} {pm v : Nat}
    (h : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en → v ∉ delVars en)
    (k : Nat) : ∀ (n : Nat) (t : Built.State), getV (delAll T b bd n pm t) v k = getV t v k
  | 0, _ => rfl
  | n + 1, t => by
    simp only [delAll, List.replicate_succ, List.foldl_cons]
    rw [show (List.replicate n pm).foldl (T.delStep b bd) (T.delStep b bd t pm) =
      delAll T b bd n pm (T.delStep b bd t pm) from rfl, getV_delAll_ne h k n,
      getV_delStep_ne h]

theorem flatMap_delP {xs : List Built.Eff} {pm : Nat} (h : ∀ x ∈ xs, x = .delete pm) :
    xs.flatMap delP = List.replicate xs.length pm := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    rw [h x (List.mem_cons_self ..)]
    simp [delP, ih fun y hy => h y (List.mem_cons_of_mem _ hy), List.replicate_succ]

/-- An action whose effects split in a delete of the parent's row and writes of other vars: its
successors are the delete's, then the writes' from it. -/
theorem effects_split_del {b : Action} {bd : List Nat} {S : Built.State} {P : Built.Eff → Bool}
    {q : Nat → Bool} {pm : Nat} (h : SplitDel T b bd S P q pm) (t : Built.State) :
    t ∈ T.effects b bd S ↔ ∃ t1 ∈ T.effects { b with effects := b.effects.filter P } bd S,
      t ∈ T.effects { b with effects := b.effects.filter fun x => !P x } bd t1 := by
  obtain ⟨n, hn⟩ : ∃ n, (b.effects.filter P).length = n := ⟨_, rfl⟩
  have hdA : ∀ x ∈ b.effects.filter P, x = .delete pm := fun x hx =>
    h.delA x (List.mem_filter.mp hx).1 (List.mem_filter.mp hx).2
  have hdC : ∀ x ∈ (b.effects.filter fun x => !P x), isDelete x = false := fun x hx =>
    h.delC x (List.mem_filter.mp hx).1 (by simpa using (List.mem_filter.mp hx).2)
  -- The deletes of the whole are the first group's.
  have hdels : b.effects.flatMap delP = List.replicate n pm := by
    rw [flatMap_filter_nil (fun x => !P x) delP b.effects fun x hx hp => by
      have := h.delC x hx (by simpa using hp)
      cases x <;> simp_all [isDelete, delP]]
    simp only [Bool.not_not]
    rw [flatMap_delP hdA, hn]
  have hW : b.effects.flatMap (effW T b bd S) =
      (b.effects.filter fun x => !P x).flatMap (effW T b bd S) :=
    flatMap_filter_nil P _ _ fun x hx hp => by rw [h.delA x hx hp]; rfl
  have hCh : b.effects.flatMap (effC S bd) =
      (b.effects.filter fun x => !P x).flatMap (effC S bd) :=
    flatMap_filter_nil P _ _ fun x hx hp => by rw [h.delA x hx hp]; rfl
  -- The second group's writes and choices avoid the delete's vars.
  have hWv : ∀ en, T.ent? (b.params.getD pm ⟨0, .existing⟩).ent = some en →
      ∀ e ∈ (b.effects.filter fun x => !P x).flatMap (effW T b bd S), e.1 ∉ delVars en := by
    intro en hen e he hv
    obtain ⟨x, hx, hex⟩ := List.mem_flatMap.mp he
    have h1 := h.writes x (List.mem_filter.mp hx).1 (by simpa using (List.mem_filter.mp hx).2) e hex
    rw [h.vars en hen _ hv] at h1
    cases h1
  -- The first group: the delete of the row.
  have hA : T.effects { b with effects := b.effects.filter P } bd S = [delAll T b bd n pm S] := by
    simp only [TS.effects, fold_all]
    have hWA : (b.effects.filter P).flatMap (effW T { b with effects := b.effects.filter P } bd S)
        = [] := by
      rw [List.flatMap_eq_nil_iff]
      intro x hx
      rw [hdA x hx]; rfl
    have hCA : (b.effects.filter P).flatMap (effC S bd) = [] := by
      rw [List.flatMap_eq_nil_iff]
      intro x hx
      rw [hdA x hx]; rfl
    rw [hWA, hCA, flatMap_delP hdA, hn]
    simp [TS.applyPick, TS.picks, delAll]
    rfl
  -- The second group, from the delete: it reads and writes as from `S`.
  have hkeep : ∀ x ∈ (b.effects.filter fun x => !P x), ∀ v ∈ effReads x, ∀ k,
      getV S v k = getV (delAll T b bd n pm S) v k := by
    intro x hx v hv k
    have hq := h.reads x (List.mem_filter.mp hx).1 (by simpa using (List.mem_filter.mp hx).2) v hv
    rw [getV_delAll_ne (fun en hen hvd => by rw [h.vars en hen v hvd] at hq; cases hq) k n S]
  have hC : T.effects { b with effects := b.effects.filter fun x => !P x } bd
      (delAll T b bd n pm S) =
        (TS.picks (((b.effects.filter fun x => !P x).flatMap (effC S bd)).map fun (v, p, vs) =>
          (v, bd.getD p 0, vs))).map (TS.applyPick (TS.applyPick (delAll T b bd n pm S)
            ((b.effects.filter fun x => !P x).flatMap (effW T b bd S)))) := by
    rw [effects_canon _ hdC]
    simp only [effW_with]
    rw [flatMap_congr_mem (g := effC S bd) fun x hx => (effC_congr (hkeep x hx)).symm,
      flatMap_congr_mem (g := effW T b bd S) fun x hx => (effW_congr (hkeep x hx)).symm]
  -- The whole.
  have hall : T.effects b bd S =
      (TS.picks (((b.effects.filter fun x => !P x).flatMap (effC S bd)).map fun (v, p, vs) =>
          (v, bd.getD p 0, vs))).map (TS.applyPick (TS.applyPick (delAll T b bd n pm S)
            ((b.effects.filter fun x => !P x).flatMap (effW T b bd S)))) := by
    simp only [TS.effects, fold_all, List.nil_append]
    rw [hdels, ← hW, ← hCh]
    have hfilt : ((b.effects.flatMap (effC S bd)).filter fun c =>
        !(List.replicate n pm).contains c.2.1) = b.effects.flatMap (effC S bd) := by
      rw [List.filter_eq_self]
      intro c hc
      obtain ⟨x, hx, hcx⟩ := List.mem_flatMap.mp hc
      have hP : P x = false := by
        cases hp : P x
        · rfl
        · rw [h.delA x hx hp] at hcx; cases hcx
      have hne := (h.choices x hx hP c hcx).2
      simp [List.mem_replicate, hne]
    rw [hfilt, hW]
    rw [show (List.replicate n pm).foldl (T.delStep b bd)
        (TS.applyPick S ((b.effects.filter fun x => !P x).flatMap (effW T b bd S))) =
        delAll T b bd n pm (TS.applyPick S _) from rfl, delAll_applyPick hWv]
  rw [hall, hA]
  simp only [List.mem_singleton, exists_eq_left, hC]

end RdraIsh.Deep
