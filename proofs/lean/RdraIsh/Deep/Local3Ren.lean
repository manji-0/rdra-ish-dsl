import RdraIsh.Deep.Local3
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# Renaming the params of a built action

docs/design/lean-deep-compile.md, "Core₃". The check of `Core₃ₐ` splits a two-entity action in
two and renames each part's params (`Pred.ren`, `Eff.ren`). A renamed guard or effect under a
binding that puts each renamed param at the slot the original put the param at reads and writes
as the original (`eval_ren`, `effects_ren`).
-/

namespace RdraIsh.Deep

variable {T : TS}

theorem slotAt_ren {σ : Nat → Nat} {P P' B : List Nat} {a : Built.At}
    (h : ∀ p ∈ a.param?.toList, P'.getD (σ p) 0 = P.getD p 0) :
    TS.slotAt P' B (a.ren σ) = TS.slotAt P B a := by
  cases a <;> simp_all [Built.At.ren, Built.At.param?, TS.slotAt]

theorem operand_ren {σ : Nat → Nat} {S t : Built.State} {P P' B : List Nat} {x : Built.Term}
    (h : ∀ p ∈ x.params, P'.getD (σ p) 0 = P.getD p 0) :
    T.operand S t P' B (x.ren σ) = T.operand S t P B x := by
  cases x with
  | slot v a =>
    have hs := slotAt_ren (B := B) (σ := σ) (a := a) (fun p hp => h p (by simpa [Built.Term.params] using hp))
    cases a <;> simp only [Built.Term.ren, Built.At.ren, TS.operand] at hs ⊢ <;> rw [hs]
  | index a =>
    have hs := slotAt_ren (B := B) (σ := σ) (a := a) (fun p hp => h p (by simpa [Built.Term.params] using hp))
    simp only [Built.Term.ren, TS.operand, hs]
  | lit _ => rfl
  | int _ => rfl
  | now => rfl

theorem eval_ren {σ : Nat → Nat} {S t : Built.State} {P P' : List Nat} :
    ∀ (g : Built.Pred) (B : List Nat), (∀ p ∈ g.params, P'.getD (σ p) 0 = P.getD p 0) →
      T.eval S t P' B (g.ren σ) = T.eval S t P B g
  | .tt, _, _ => by simp [Built.Pred.ren, TS.eval]
  | .ff, _, _ => by simp [Built.Pred.ren, TS.eval]
  | .cmp l op r, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    rw [operand_ren fun p hp => h p (by simp [Built.Pred.params, hp]),
      operand_ren fun p hp => h p (by simp [Built.Pred.params, hp])]
  | .inn x ys, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    rw [operand_ren fun p hp => h p (by simp [Built.Pred.params, hp])]
    rw [Bool.eq_iff_iff]
    simp only [List.any_eq_true, List.mem_attach, true_and, Subtype.exists]
    constructor
    · rintro ⟨y, hy, hc⟩
      obtain ⟨y0, hy0, rfl⟩ := List.mem_map.mp hy
      refine ⟨y0, hy0, ?_⟩
      rwa [operand_ren fun p hp => h p (by
        simp only [Built.Pred.params, List.mem_append, List.mem_flatMap]
        exact Or.inr ⟨y0, hy0, hp⟩)] at hc
    · rintro ⟨y0, hy0, hc⟩
      refine ⟨y0.ren σ, List.mem_map_of_mem hy0, ?_⟩
      rwa [operand_ren fun p hp => h p (by
        simp only [Built.Pred.params, List.mem_append, List.mem_flatMap]
        exact Or.inr ⟨y0, hy0, hp⟩)]
  | .not p, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    rw [eval_ren p B fun q hq => h q (by simpa [Built.Pred.params] using hq)]
  | .and ps, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    rw [Bool.eq_iff_iff]
    simp only [List.all_eq_true, List.mem_attach, Subtype.forall]
    constructor
    · intro hall p hp
      have := hall (p.ren σ) (List.mem_map.mpr ⟨⟨p, hp⟩, List.mem_attach _ _, rfl⟩)
      rwa [eval_ren p B fun q hq => h q (by
        simp only [Built.Pred.params, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
        exact ⟨p, hp, hq⟩)] at this
    · intro hall p' hp'
      obtain ⟨⟨p, hp⟩, -, rfl⟩ := List.mem_map.mp hp'
      rw [eval_ren p B fun q hq => h q (by
        simp only [Built.Pred.params, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
        exact ⟨p, hp, hq⟩)]
      exact hall p hp
  | .or ps, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    rw [Bool.eq_iff_iff]
    simp only [List.any_eq_true, List.mem_attach, true_and, Subtype.exists]
    constructor
    · rintro ⟨p', hp', hev⟩
      obtain ⟨⟨p, hp⟩, -, rfl⟩ := List.mem_map.mp hp'
      refine ⟨p, hp, ?_⟩
      rwa [eval_ren p B fun q hq => h q (by
        simp only [Built.Pred.params, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
        exact ⟨p, hp, hq⟩)] at hev
    · rintro ⟨p, hp, hev⟩
      refine ⟨p.ren σ, List.mem_map.mpr ⟨⟨p, hp⟩, List.mem_attach _ _, rfl⟩, ?_⟩
      rwa [eval_ren p B fun q hq => h q (by
        simp only [Built.Pred.params, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
        exact ⟨p, hp, hq⟩)]
  | .all e p, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    congr 1
    funext k
    rw [eval_ren p (B ++ [k]) fun q hq => h q (by simpa [Built.Pred.params] using hq)]
  | .any e p, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    congr 1
    funext k
    rw [eval_ren p (B ++ [k]) fun q hq => h q (by simpa [Built.Pred.params] using hq)]
  | .count e p op n, B, h => by
    simp only [Built.Pred.ren, TS.eval]
    congr 3
    apply List.filter_congr
    intro k _
    rw [eval_ren p (B ++ [k]) fun q hq => h q (by simpa [Built.Pred.params] using hq)]

/-! ## Effects -/

/-- The params an effect reads its binding at: its row's and its assignment's. -/
def effBinds : Built.Eff → List Nat
  | .create p | .delete p | .trans _ p _ | .choose _ p _ => [p]
  | .assign _ p (.lit _) => [p]
  | .assign _ p (.param q) => [p, q]
  | .tick => []

/-- An accumulator of the effects with its params renamed. -/
def accRen (σ : Nat → Nat) : TS.Acc → TS.Acc
  | (t, del, ch) => (t, del.map σ, ch.map fun (v, p, vs) => (v, σ p, vs))

/-- What renaming asks of an effect of `b` and the renamed action `b'` under bindings `bd` and
`bd'`: the renamed param binds the same slot, and names the same entity. -/
def RenOk (σ : Nat → Nat) (b b' : Action) (bd bd' : List Nat) (x : Built.Eff) : Prop :=
  (∀ p ∈ effBinds x, bd'.getD (σ p) 0 = bd.getD p 0) ∧
    ∀ p ∈ x.row?.toList, (b'.params.getD (σ p) ⟨0, .existing⟩).ent =
      (b.params.getD p ⟨0, .existing⟩).ent

theorem effStep_ren {σ : Nat → Nat} {b b' : Action} {bd bd' : List Nat} (S : Built.State)
    (acc : TS.Acc) {x : Built.Eff} (h : RenOk σ b b' bd bd' x) :
    T.effStep b' bd' S (accRen σ acc) (x.ren σ) = accRen σ (T.effStep b bd S acc x) := by
  obtain ⟨t, del, ch⟩ := acc
  obtain ⟨hb, he⟩ := h
  cases x with
  | create p =>
    have h1 := hb p (by simp [effBinds])
    have h2 := he p (by simp [Built.Eff.row?])
    simp only [Built.Eff.ren, TS.effStep, accRen, h1, h2]
    split <;> rfl
  | delete p => simp [Built.Eff.ren, TS.effStep, accRen]
  | assign v p rhs =>
    have h1 := hb p (by cases rhs <;> simp [effBinds])
    cases rhs with
    | lit x => simp only [Built.Eff.ren, Built.Rhs.ren, TS.effStep, accRen, h1]
    | param q =>
      have h2 := hb q (by simp [effBinds])
      simp only [Built.Eff.ren, Built.Rhs.ren, TS.effStep, accRen, h1, h2]
  | trans v p arms =>
    have h1 := hb p (by simp [effBinds])
    simp only [Built.Eff.ren, TS.effStep, accRen, h1]
    split <;> simp_all
  | choose v p vs => simp [Built.Eff.ren, TS.effStep, accRen]
  | tick => rfl

theorem fold_ren {σ : Nat → Nat} {b b' : Action} {bd bd' : List Nat} (S : Built.State) :
    ∀ (xs : List Built.Eff) (acc : TS.Acc), (∀ x ∈ xs, RenOk σ b b' bd bd' x) →
      (xs.map (·.ren σ)).foldl (T.effStep b' bd' S) (accRen σ acc) =
        accRen σ (xs.foldl (T.effStep b bd S) acc)
  | [], _, _ => rfl
  | x :: xs, acc, h => by
    simp only [List.map_cons, List.foldl_cons]
    rw [effStep_ren S acc (h x (List.mem_cons_self ..))]
    exact fold_ren S xs _ fun y hy => h y (List.mem_cons_of_mem _ hy)

/-- The params a fold of effects leaves in its deletes and choices are row params of them. -/
theorem fold_rows {b : Action} {bd : List Nat} (S : Built.State) :
    ∀ (xs : List Built.Eff) (acc : TS.Acc),
      ∀ p, (p ∈ (xs.foldl (T.effStep b bd S) acc).2.1 ∨
        ∃ v vs, (v, p, vs) ∈ (xs.foldl (T.effStep b bd S) acc).2.2) →
        (p ∈ acc.2.1 ∨ ∃ v vs, (v, p, vs) ∈ acc.2.2) ∨ ∃ x ∈ xs, x.row? = some p
  | [], _, _, h => Or.inl h
  | x :: xs, (t, del, ch), p, h => by
    simp only [List.foldl_cons] at h
    rcases fold_rows S xs _ p h with h' | ⟨y, hy, hyp⟩
    · cases x with
      | create q => simp only [TS.effStep] at h'; split at h' <;> exact Or.inl h'
      | delete q =>
        simp only [TS.effStep, List.mem_append, List.mem_singleton] at h'
        rcases h' with (h' | rfl) | h'
        · exact Or.inl (Or.inl h')
        · exact Or.inr ⟨_, List.mem_cons_self .., rfl⟩
        · exact Or.inl (Or.inr h')
      | assign v q rhs => exact Or.inl h'
      | trans v q arms =>
        simp only [TS.effStep] at h'
        split at h'
        · exact Or.inl h'
        · exact Or.inl h'
        · simp only [List.mem_append, List.mem_singleton, Prod.mk.injEq] at h'
          rcases h' with h' | ⟨v', vs', h' | ⟨-, rfl, -⟩⟩
          · exact Or.inl (Or.inl h')
          · exact Or.inl (Or.inr ⟨v', vs', h'⟩)
          · exact Or.inr ⟨_, List.mem_cons_self .., rfl⟩
      | choose v q vs =>
        simp only [TS.effStep, List.mem_append, List.mem_singleton, Prod.mk.injEq] at h'
        rcases h' with h' | ⟨v', vs', h' | ⟨-, rfl, -⟩⟩
        · exact Or.inl (Or.inl h')
        · exact Or.inl (Or.inr ⟨v', vs', h'⟩)
        · exact Or.inr ⟨_, List.mem_cons_self .., rfl⟩
      | tick => exact Or.inl h'
    · exact Or.inr ⟨y, List.mem_cons_of_mem _ hy, hyp⟩

/-- A renamed action whose effects rename the original's has its successors, under a binding
that binds each renamed param where the original bound it. -/
theorem effects_ren {σ : Nat → Nat} (hinj : ∀ p q, σ p = σ q → p = q) {b b' : Action}
    {bd bd' : List Nat} (S : Built.State) (heff : b'.effects = b.effects.map (·.ren σ))
    (h : ∀ x ∈ b.effects, RenOk σ b b' bd bd' x) :
    T.effects b' bd' S = T.effects b bd S := by
  have hl : b'.effects.foldl (T.effStep b' bd' S) (S, [], []) =
      accRen σ (b.effects.foldl (T.effStep b bd S) (S, [], [])) := by
    rw [heff]; exact fold_ren S b.effects (S, [], []) h
  simp only [TS.effects]
  rw [hl]
  generalize hr : b.effects.foldl (T.effStep b bd S) (S, [], []) = r
  have hrows := fun p hp =>
    (fold_rows (T := T) (b := b) (bd := bd) S b.effects (S, [], []) p hp).resolve_left (by simp)
  rw [hr] at hrows
  obtain ⟨t, del, ch⟩ := r
  simp only [accRen]
  have hrow : ∀ p, (p ∈ del ∨ ∃ v vs, (v, p, vs) ∈ ch) →
      bd'.getD (σ p) 0 = bd.getD p 0 ∧
        (b'.params.getD (σ p) ⟨0, .existing⟩).ent = (b.params.getD p ⟨0, .existing⟩).ent := by
    intro p hp
    obtain ⟨x, hx, hxp⟩ := hrows p hp
    obtain ⟨hb, he⟩ := h x hx
    refine ⟨hb p ?_, he p (by simp [hxp])⟩
    cases x <;> simp_all [Built.Eff.row?, effBinds]
    rename_i rhs
    cases rhs <;> simp
  -- The deletes.
  have hdel : ∀ (ds : List Nat) (t : Built.State), (∀ p ∈ ds, p ∈ del) →
      (ds.map σ).foldl (T.delStep b' bd') t = ds.foldl (T.delStep b bd) t := by
    intro ds
    induction ds with
    | nil => intro _ _; rfl
    | cons p ds ih =>
      intro t hds
      simp only [List.map_cons, List.foldl_cons]
      obtain ⟨h1, h2⟩ := hrow p (Or.inl (hds p (List.mem_cons_self ..)))
      rw [show T.delStep b' bd' t (σ p) = T.delStep b bd t p by unfold TS.delStep; rw [h2, h1]]
      exact ih _ fun q hq => hds q (List.mem_cons_of_mem _ hq)
  rw [hdel del t fun p hp => hp]
  congr 1
  rw [List.filter_map, List.map_map]
  have hf : List.filter ((fun x : Nat × Nat × List Nat => !(List.map σ del).contains x.2.1) ∘
      fun x => (x.1, σ x.2.1, x.2.2)) ch = List.filter (fun x => !del.contains x.2.1) ch := by
    apply List.filter_congr
    intro ⟨v, p, vs⟩ _
    simp only [Function.comp_def]
    congr 1
    rw [Bool.eq_iff_iff]
    simp only [List.contains_iff_mem, List.mem_map]
    exact ⟨fun ⟨q, hq, hqp⟩ => hinj q p hqp ▸ hq, fun hp => ⟨p, hp, rfl⟩⟩
  rw [hf]
  congr 1
  apply List.map_congr_left
  intro ⟨v, p, vs⟩ hm
  have hm' := (List.mem_filter.mp hm).1
  have := (hrow p (Or.inr ⟨v, vs, hm'⟩)).1
  simp only [List.getD_eq_getElem?_getD] at this
  simp [this]

end RdraIsh.Deep
