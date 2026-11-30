import RdraIsh.Deep.Local3Ren
import RdraIsh.Deep.Local2Inj
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The effects of an action that writes two rows apart

docs/design/lean-deep-compile.md, "Core₃". A built action's successors are its immediate writes
and one pick of its choices, applied to the pre-state (`effects_canon`). When its effects split
in two groups that write disjoint vars, and no effect deletes, its successors are those of the
first group, then of the second from each of them (`effects_split`).
-/

namespace RdraIsh.Deep

variable {T : TS}

/-! ## Writes on disjoint vars commute -/

theorem applyPick_append (t : Built.State) (L1 L2 : List (Nat × Nat × Nat)) :
    TS.applyPick t (L1 ++ L2) = TS.applyPick (TS.applyPick t L1) L2 := by
  simp [TS.applyPick, List.foldl_append]

theorem applyPick_cons (t : Built.State) (e : Nat × Nat × Nat) (L : List (Nat × Nat × Nat)) :
    TS.applyPick t (e :: L) = TS.applyPick (setV t e.1 e.2.1 e.2.2) L := by
  obtain ⟨v, k, x⟩ := e
  rfl

theorem setV_applyPick {v k x : Nat} :
    ∀ (L : List (Nat × Nat × Nat)) (t : Built.State), (∀ e ∈ L, e.1 ≠ v) →
      TS.applyPick (setV t v k x) L = setV (TS.applyPick t L) v k x
  | [], _, _ => rfl
  | e :: L, t, h => by
    rw [applyPick_cons, applyPick_cons, setV_comm (Ne.symm (h e (List.mem_cons_self ..))),
      setV_applyPick L _ fun e' he' => h e' (List.mem_cons_of_mem _ he')]

/-- Writes split by a predicate on their vars apply as the writes of one side, then the other. -/
theorem applyPick_split (q : Nat → Bool) :
    ∀ (L : List (Nat × Nat × Nat)) (t : Built.State),
      TS.applyPick t L = TS.applyPick (TS.applyPick t (L.filter fun e => q e.1))
        (L.filter fun e => !q e.1)
  | [], _ => rfl
  | e :: L, t => by
    obtain ⟨v, k, x⟩ := e
    rw [applyPick_cons, applyPick_split q L]
    cases hq : q v
    · simp only [List.filter_cons, hq, Bool.false_eq_true, ↓reduceIte, Bool.not_false]
      rw [applyPick_cons]
      simp only
      rw [setV_applyPick _ _ fun e' he' => by
        intro hv
        have := (List.mem_filter.mp he').2
        rw [hv, hq] at this
        cases this]
    · simp only [List.filter_cons, hq, ↓reduceIte, Bool.not_true, Bool.false_eq_true]
      rw [applyPick_cons]

theorem getV_applyPick_ne {v k : Nat} :
    ∀ (L : List (Nat × Nat × Nat)) (t : Built.State), (∀ e ∈ L, e.1 ≠ v) →
      getV (TS.applyPick t L) v k = getV t v k
  | [], _, _ => rfl
  | e :: L, t, h => by
    rw [applyPick_cons, getV_applyPick_ne L _ fun e' he' => h e' (List.mem_cons_of_mem _ he'),
      getV_setV_ne (Or.inl (h e (List.mem_cons_self ..)))]

/-! ## The canonical form of the effects -/

/-- The writes an effect makes at once, read on pre-state `s`. -/
def effW (T : TS) (a : Action) (b : List Nat) (s : Built.State) : Built.Eff → List (Nat × Nat × Nat)
  | .create p =>
    match T.ent? (a.params.getD p ⟨0, .existing⟩).ent with
    | some en => [(en.exists, b.getD p 0, 1)]
    | none => []
  | .assign v p rhs =>
    let x := match rhs with
      | .lit x => x
      | .param q =>
        match (T.var? v).map (·.dom) with
        | some (Dom.inst _ true) => b.getD q 0 + 1
        | _ => b.getD q 0
    [(v, b.getD p 0, x)]
  | .trans v p arms =>
    match (arms.filter (·.src == getV s v (b.getD p 0))).map (·.dst) with
    | [x] => [(v, b.getD p 0, x)]
    | _ => []
  | _ => []

/-- The choices an effect leaves, read on pre-state `s`. -/
def effC (s : Built.State) (b : List Nat) : Built.Eff → List (Nat × Nat × List Nat)
  | .trans v p arms =>
    match (arms.filter (·.src == getV s v (b.getD p 0))).map (·.dst) with
    | [] => []
    | [_] => []
    | xs => [(v, p, xs)]
  | .choose v p vs => [(v, p, vs)]
  | _ => []

def isDelete : Built.Eff → Bool
  | .delete _ => true
  | _ => false

theorem effStep_canon {a : Action} {b : List Nat} (s t : Built.State) (del : List Nat)
    (ch : List (Nat × Nat × List Nat)) (x : Built.Eff) (hx : isDelete x = false) :
    T.effStep a b s (t, del, ch) x = (TS.applyPick t (effW T a b s x), del, ch ++ effC s b x) := by
  cases x with
  | create p =>
    simp only [TS.effStep, effW, effC]
    cases T.ent? (a.params.getD p ⟨0, .existing⟩).ent <;> simp [TS.applyPick]
  | delete p => simp [isDelete] at hx
  | assign v p rhs =>
    simp only [TS.effStep, effW, effC, List.append_nil, Prod.mk.injEq, and_true]
    rfl
  | trans v p arms =>
    simp only [TS.effStep, effW, effC]
    generalize (arms.filter (·.src == getV s v (b.getD p 0))).map (·.dst) = L
    match L with
    | [] => simp [TS.applyPick]
    | [x] => simp [TS.applyPick]
    | x :: y :: rest => simp [TS.applyPick]
  | choose v p vs => simp [TS.effStep, effW, effC, TS.applyPick]
  | tick => simp [TS.effStep, effW, effC, TS.applyPick]

theorem fold_canon {a : Action} {b : List Nat} (s : Built.State) :
    ∀ (xs : List Built.Eff) (t : Built.State) (del : List Nat) (ch : List (Nat × Nat × List Nat)),
      (∀ x ∈ xs, isDelete x = false) →
      xs.foldl (T.effStep a b s) (t, del, ch) =
        (TS.applyPick t (xs.flatMap (effW T a b s)), del, ch ++ xs.flatMap (effC s b))
  | [], t, del, ch, _ => by simp [TS.applyPick]
  | x :: xs, t, del, ch, h => by
    simp only [List.foldl_cons, List.flatMap_cons, applyPick_append]
    rw [effStep_canon s t del ch x (h x (List.mem_cons_self ..)),
      fold_canon (a := a) (b := b) s xs _ _ _ fun y hy => h y (List.mem_cons_of_mem _ hy)]
    simp

/-- An action without deletes: its successors are its immediate writes and one pick of its
choices. -/
theorem effects_canon {a : Action} {b : List Nat} (s : Built.State)
    (h : ∀ x ∈ a.effects, isDelete x = false) :
    T.effects a b s = (TS.picks ((a.effects.flatMap (effC s b)).map fun (v, p, vs) =>
      (v, b.getD p 0, vs))).map (TS.applyPick (TS.applyPick s (a.effects.flatMap (effW T a b s)))) := by
  simp only [TS.effects]
  rw [fold_canon s a.effects s [] [] h]
  simp only [List.foldl_nil, List.nil_append]
  rw [List.filter_eq_self.mpr (by simp)]

/-! ## Picks -/

/-- A pick of choices `L`: one value of each, in order. -/
def PickOf : List (Nat × Nat × List Nat) → List (Nat × Nat × Nat) → Prop
  | [], [] => True
  | (v, k, vs) :: L, (v', k', x) :: pk => v' = v ∧ k' = k ∧ x ∈ vs ∧ PickOf L pk
  | _, _ => False

theorem mem_picks : ∀ {L : List (Nat × Nat × List Nat)} {pk : List (Nat × Nat × Nat)},
    pk ∈ TS.picks L ↔ PickOf L pk
  | [], pk => by cases pk <;> simp [TS.picks, PickOf]
  | (v, k, vs) :: L, pk => by
    simp only [TS.picks, List.mem_flatMap, List.mem_map]
    constructor
    · rintro ⟨x, hx, pk', hpk', rfl⟩
      exact ⟨rfl, rfl, hx, mem_picks.mp hpk'⟩
    · intro h
      match pk, h with
      | (v', k', x) :: pk', h =>
        obtain ⟨hv, hk, hx, h'⟩ := h
        subst hv; subst hk
        exact ⟨x, hx, pk', mem_picks.mpr h', rfl⟩

theorem pickOf_filter (q : Nat → Bool) :
    ∀ {L : List (Nat × Nat × List Nat)} {pk : List (Nat × Nat × Nat)}, PickOf L pk →
      PickOf (L.filter fun c => q c.1) (pk.filter fun e => q e.1)
  | [], [], _ => trivial
  | (v, k, vs) :: L, (v', k', x) :: pk, ⟨hv, hk, hx, h⟩ => by
    obtain rfl := hv
    obtain rfl := hk
    cases hq : q v'
    · simp only [List.filter_cons, hq, Bool.false_eq_true, ↓reduceIte]
      exact pickOf_filter q h
    · simp only [List.filter_cons, hq, ↓reduceIte]
      exact ⟨rfl, rfl, hx, pickOf_filter q h⟩

theorem pickOf_merge (q : Nat → Bool) :
    ∀ {L : List (Nat × Nat × List Nat)} {pkA pkC : List (Nat × Nat × Nat)},
      PickOf (L.filter fun c => q c.1) pkA → PickOf (L.filter fun c => !q c.1) pkC →
      ∃ pk, PickOf L pk ∧ (pk.filter fun e => q e.1) = pkA ∧ (pk.filter fun e => !q e.1) = pkC
  | [], [], [], _, _ => ⟨[], trivial, rfl, rfl⟩
  | [], _ :: _, _, hA, _ => by simp [PickOf] at hA
  | [], [], _ :: _, _, hC => by simp [PickOf] at hC
  | (v, k, vs) :: L, pkA, pkC, hA, hC => by
    cases hq : q v
    · simp only [List.filter_cons, hq, Bool.false_eq_true, ↓reduceIte, Bool.not_false] at hA hC
      match pkC, hC with
      | (v', k', x) :: pkC', ⟨hv, hk, hx, hC'⟩ =>
        obtain ⟨pk, hpk, h1, h2⟩ := pickOf_merge q hA hC'
        refine ⟨(v, k, x) :: pk, ⟨rfl, rfl, hx, hpk⟩, ?_, ?_⟩
        · simp [hq, h1]
        · simp [hq, h2, hv, hk]
    · simp only [List.filter_cons, hq, ↓reduceIte, Bool.not_true, Bool.false_eq_true] at hA hC
      match pkA, hA with
      | (v', k', x) :: pkA', ⟨hv, hk, hx, hA'⟩ =>
        obtain ⟨pk, hpk, h1, h2⟩ := pickOf_merge q hA' hC
        refine ⟨(v, k, x) :: pk, ⟨rfl, rfl, hx, hpk⟩, ?_, ?_⟩
        · simp [hq, h1, hv, hk]
        · simp [hq, h2]

theorem pickOf_vars : ∀ {L : List (Nat × Nat × List Nat)} {pk : List (Nat × Nat × Nat)},
    PickOf L pk → ∀ e ∈ pk, ∃ c ∈ L, c.1 = e.1
  | [], [], _, e, he => by simp at he
  | (v, k, vs) :: L, (v', k', x) :: pk, ⟨hv, _, _, h⟩, e, he => by
    rcases List.mem_cons.mp he with rfl | he
    · exact ⟨_, List.mem_cons_self .., hv.symm⟩
    · obtain ⟨c, hc, hce⟩ := pickOf_vars h e he
      exact ⟨c, List.mem_cons_of_mem _ hc, hce⟩

/-! ## Two groups of effects on disjoint vars -/

/-- The vars an effect reads on the pre-state. -/
def effReads : Built.Eff → List Nat
  | .trans v _ _ => [v]
  | _ => []

theorem flatMap_split {α β : Type} (P : α → Bool) (g : β → Bool) (f : α → List β) :
    ∀ (xs : List α), (∀ x ∈ xs, ∀ y ∈ f x, g y = P x) →
      (xs.flatMap f).filter g = (xs.filter P).flatMap f
  | [], _ => rfl
  | x :: xs, h => by
    simp only [List.flatMap_cons, List.filter_append, List.filter_cons]
    rw [flatMap_split P g f xs fun y hy => h y (List.mem_cons_of_mem _ hy)]
    cases hp : P x
    · simp only [Bool.false_eq_true, ↓reduceIte]
      rw [List.filter_eq_nil_iff.mpr fun y hy => by simp [h x (List.mem_cons_self ..) y hy, hp]]
      rfl
    · simp only [↓reduceIte, List.flatMap_cons]
      rw [List.filter_eq_self.mpr fun y hy => by simp [h x (List.mem_cons_self ..) y hy, hp]]

/-- What splitting an action's effects asks: no deletes; the first group writes and chooses vars
`q` holds of, the second the others, and reads only those. -/
structure SplitOk (T : TS) (b : Action) (bd : List Nat) (S : Built.State) (P : Built.Eff → Bool)
    (q : Nat → Bool) : Prop where
  del : ∀ x ∈ b.effects, isDelete x = false
  writes : ∀ x ∈ b.effects, ∀ w ∈ effW T b bd S x, q w.1 = P x
  choices : ∀ x ∈ b.effects, ∀ c ∈ effC S bd x, q c.1 = P x
  reads : ∀ x ∈ b.effects, P x = false → ∀ v ∈ effReads x, q v = false

theorem effW_congr {b : Action} {bd : List Nat} {S S' : Built.State} {x : Built.Eff}
    (h : ∀ v ∈ effReads x, ∀ k, getV S v k = getV S' v k) : effW T b bd S x = effW T b bd S' x := by
  cases x with
  | trans v p arms => simp only [effW, h v (by simp [effReads])]
  | _ => rfl

theorem effC_congr {bd : List Nat} {S S' : Built.State} {x : Built.Eff}
    (h : ∀ v ∈ effReads x, ∀ k, getV S v k = getV S' v k) : effC S bd x = effC S' bd x := by
  cases x with
  | trans v p arms => simp only [effC, h v (by simp [effReads])]
  | _ => rfl

theorem flatMap_congr_mem {α β : Type} {f g : α → List β} :
    ∀ {xs : List α}, (∀ x ∈ xs, f x = g x) → xs.flatMap f = xs.flatMap g
  | [], _ => rfl
  | x :: xs, h => by
    simp only [List.flatMap_cons, h x (List.mem_cons_self ..),
      flatMap_congr_mem fun y hy => h y (List.mem_cons_of_mem _ hy)]

/-- The choices of the whole with their slots, filtered by their vars, are a group's. -/
theorem choices_split {bd : List Nat} {S : Built.State} {P : Built.Eff → Bool} {q : Nat → Bool}
    {xs : List Built.Eff} (h : ∀ x ∈ xs, ∀ c ∈ effC S bd x, q c.1 = P x) (pos : Bool) :
    ((xs.flatMap (effC S bd)).map fun (v, p, vs) => (v, bd.getD p 0, vs)).filter
        (fun c => q c.1 == pos) =
      ((xs.filter fun x => P x == pos).flatMap (effC S bd)).map
        fun (v, p, vs) => (v, bd.getD p 0, vs) := by
  rw [List.filter_map]
  congr 1
  exact flatMap_split _ _ _ _ fun x hx c hc => by simp [Function.comp_def, h x hx c hc]

theorem effW_with (b : Action) (E : List Built.Eff) :
    effW T { b with effects := E } = effW T b := rfl

/-- An action whose effects split in two groups on disjoint vars: its successors are the first
group's, then the second's from each of them. -/
theorem effects_split {b : Action} {bd : List Nat} {S : Built.State} {P : Built.Eff → Bool}
    {q : Nat → Bool} (h : SplitOk T b bd S P q) (t : Built.State) :
    t ∈ T.effects b bd S ↔ ∃ t1 ∈ T.effects { b with effects := b.effects.filter P } bd S,
      t ∈ T.effects { b with effects := b.effects.filter fun x => !P x } bd t1 := by
  have hdA : ∀ x ∈ (b.effects.filter P), isDelete x = false :=
    fun x hx => h.del x (List.mem_filter.mp hx).1
  have hdC : ∀ x ∈ (b.effects.filter fun x => !P x), isDelete x = false :=
    fun x hx => h.del x (List.mem_filter.mp hx).1
  -- The writes and choices of each group, filtered from the whole's by their vars.
  have hWA : (b.effects.flatMap (effW T b bd S)).filter (fun e => q e.1) =
      (b.effects.filter P).flatMap (effW T b bd S) :=
    flatMap_split P _ _ _ fun x hx w hw => h.writes x hx w hw
  have hWC : (b.effects.flatMap (effW T b bd S)).filter (fun e => !q e.1) =
      (b.effects.filter fun x => !P x).flatMap (effW T b bd S) :=
    flatMap_split _ _ _ _ fun x hx w hw => by simp [h.writes x hx w hw]
  have hCA := choices_split (xs := b.effects) h.choices true
  have hCC := choices_split (xs := b.effects) h.choices false
  simp only [beq_true, beq_false] at hCA hCC
  -- A state the first group reaches holds the second group's vars as `S` does.
  have hkeep : ∀ (L : List (Nat × Nat × Nat)), (∀ e ∈ L, q e.1 = true) →
      ∀ x ∈ (b.effects.filter fun x => !P x), ∀ v ∈ effReads x, ∀ k,
        getV S v k = getV (TS.applyPick S L) v k := by
    intro L hL x hx v hv k
    have hP : P x = false := by simpa using (List.mem_filter.mp hx).2
    have hq := h.reads x (List.mem_filter.mp hx).1 hP v hv
    rw [getV_applyPick_ne L S fun e he hev => by
      have := hL e he
      rw [hev, hq] at this
      cases this]
  -- The second group from such a state: its writes and choices read on `S`.
  have hC : ∀ (L : List (Nat × Nat × Nat)), (∀ e ∈ L, q e.1 = true) →
      T.effects { b with effects := b.effects.filter fun x => !P x } bd (TS.applyPick S L) =
        (TS.picks (((b.effects.filter fun x => !P x).flatMap (effC S bd)).map fun (v, p, vs) =>
          (v, bd.getD p 0, vs))).map (TS.applyPick (TS.applyPick (TS.applyPick S L)
            ((b.effects.filter fun x => !P x).flatMap (effW T b bd S)))) := by
    intro L hL
    rw [effects_canon _ hdC]
    simp only [effW_with]
    rw [flatMap_congr_mem (g := effC S bd) fun x hx => (effC_congr (hkeep L hL x hx)).symm,
      flatMap_congr_mem (g := effW T b bd S) fun x hx => (effW_congr (hkeep L hL x hx)).symm]
  -- The vars of the first group's writes and picks.
  have hvarsA : ∀ pkA, PickOf (((b.effects.filter P).flatMap (effC S bd)).map
      fun (v, p, vs) => (v, bd.getD p 0, vs)) pkA →
      ∀ e ∈ (b.effects.filter P).flatMap (effW T b bd S) ++ pkA, q e.1 = true := by
    intro pkA hpk e he
    rcases List.mem_append.mp he with he | he
    · rw [← hWA] at he; exact (List.mem_filter.mp he).2
    · obtain ⟨c, hc, hce⟩ := pickOf_vars hpk e he
      rw [← hCA] at hc
      rw [← hce]; exact (List.mem_filter.mp hc).2
  rw [effects_canon S h.del, effects_canon S hdA]
  simp only [List.mem_map, mem_picks, effW_with]
  constructor
  · rintro ⟨pk, hpk, rfl⟩
    have hA := pickOf_filter q hpk
    have hCp := pickOf_filter (fun v => !q v) hpk
    rw [hCA] at hA
    rw [hCC] at hCp
    have hL := hvarsA _ hA
    refine ⟨_, ⟨pk.filter fun e => q e.1, hA, rfl⟩, ?_⟩
    rw [← applyPick_append, hC _ hL]
    simp only [List.mem_map, mem_picks]
    refine ⟨pk.filter fun e => !q e.1, hCp, ?_⟩
    rw [← applyPick_append, ← applyPick_append, ← applyPick_append,
      applyPick_split q (_ ++ pk)]
    simp only [List.filter_append, hWA, hWC]
    simp only [← applyPick_append, List.append_assoc]
  · rintro ⟨t1, ⟨pkA, hpkA, rfl⟩, ht⟩
    have hL := hvarsA _ hpkA
    rw [← applyPick_append, hC _ hL] at ht
    simp only [List.mem_map, mem_picks] at ht
    obtain ⟨pkC, hpkC, rfl⟩ := ht
    rw [← hCA] at hpkA
    rw [← hCC] at hpkC
    obtain ⟨pk, hpk, h1, h2⟩ := pickOf_merge q hpkA hpkC
    refine ⟨pk, hpk, ?_⟩
    rw [← applyPick_append, ← applyPick_append, ← applyPick_append,
      applyPick_split q (_ ++ pk)]
    simp only [List.filter_append, hWA, hWC, h1, h2]
    simp only [← applyPick_append, List.append_assoc]

end RdraIsh.Deep
