import RdraIsh.Deep.LocalSSound
import RdraIsh.Deep.Local2Inj
import RdraIsh.Deep.Paths
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# A step of `Core₂ₐ` from a state with run marks

docs/design/lean-deep-compile.md, "Split use cases". `Core₂ₐ`'s step of an action, at the
bindings whose row is one slot (`act_step2Q`), read on a state whose rows carry run marks: the
reads of other rows do not see the marks (`parentCond_erase`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-- `act_step2`, with a condition `P` on the slot the binding gives the row. -/
theorem act_step2Q (hc : Base1 (M2 M) T β) (h2 : Core2a M) {s : State} (hI : Inv1 M T β.intMax s)
    {a : Act} {b : Action} (ha : a ∈ M.acts) (hab : actOk2 M T β.intMax a b = true)
    (P : Nat → Bool) (t : Built.State) :
    t ∈ (T.bindings (enc1 M T s) b.params).flatMap (fun bd =>
        (T.effects b bd (enc1 M T s)).filter fun t =>
          (b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) && P (bd.getD 0 0)) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ (paramAct a).ownerChoices e s,
        (parentCond M s a k os && P k) = true ∧
        ∃ r ∈ (paramAct a).post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have hab1 := actOk1_of_actOk2 hab
  have hpa : paramAct a ∈ (M2 M).acts := List.mem_map.mpr ⟨a, ha, rfl⟩
  have hab' := hab
  unfold actOk2 at hab'
  obtain ⟨e, he⟩ : ∃ e, M.ents[a.ent]? = some e := by
    cases h : M.ents[a.ent]? with
    | none => simp [h] at hab'
    | some e => exact ⟨e, rfl⟩
  obtain ⟨bi, hbi⟩ : ∃ bi, bent M T a.ent = some bi := by
    cases h : bent M T a.ent with
    | none => simp [he, h] at hab'
    | some bi => exact ⟨bi, rfl⟩
  obtain ⟨en, hen⟩ := ent_of_bent hbi
  simp only [he, hbi, Bool.and_eq_true] at hab'
  obtain ⟨⟨⟨⟨⟨⟨-, hpo⟩, hco⟩, hfo⟩, hcp⟩, hqo⟩, -⟩ := hab'
  have hq := act_step1Q (M := M2 M) hc hI hpa hab1
    (fun t bd => (((b.guards.filter isOtherRead).all fun g => T.eval (enc1 M T s) t bd [] g) &&
      (((b.guards.filter fun g => !isOtherRead g).flatMap Built.Pred.split2).all fun g =>
        T.eval (enc1 M T s) t bd [] g)) && P (bd.getD 0 0))
    (fun k os => parentCond M s a k os && P k) (by
      intro e' he' k hk ps hc1 _ t'
      have : e' = e := Option.some.inj (he'.symm.trans he)
      subst this
      rw [other_guards hc h2 hI ha he hbi hen hpo hco hfo hcp (slots_lt hk) hc1 t',
        quant_guards hc hI hqo t' (k :: ps) rfl _]
      rfl) t
  refine Iff.trans ?_ hq
  have hdp : (dropPR b).params = b.params := rfl
  rw [hdp]
  apply Iff.of_eq
  congr 1
  apply flatMap_congr'
  intro bd _
  rw [effects_dropPR]
  apply List.filter_congr
  intro t' _
  rw [all_partition isOtherRead, all_split _ _ _ _ (b.guards.filter fun g => !isOtherRead g)]
  simp only [dropPR, Bool.and_assoc, Bool.and_comm]
  rfl

/-! ## Reads of other rows without the run marks -/

theorem eval_eraseRow (x : Row) (φ : Expr) : φ.eval (eraseRow x) = φ.eval x :=
  Expr.eval_vals (x := eraseRow x) (y := x) rfl φ

theorem linkedCount_erase (s : State) (q : Quant) (slot : Nat) (row : Row) :
    (eraseS s).linkedCount q slot row = s.linkedCount q slot row := by
  simp only [State.linkedCount, row_erase, length_rows_erase, eval_eraseRow]
  rfl

theorem linkedCount_eraseRow (s : State) (q : Quant) (slot : Nat) (row : Row) :
    s.linkedCount q slot (eraseRow row) = s.linkedCount q slot row := rfl

theorem key_eraseRow (j : Nat) (x : Row) : PathNode.key (j, eraseRow x) = PathNode.key (j, x) :=
  rfl

/-- A path reads no run marks, of the state or of the step's row. -/
theorem candidates_erase (M : Model) (s : State) (ent slot : Nat) (now : Row) (r : PathRow) :
    ((eraseS s).candidates (M.pathBound (eraseS s) ent slot now none) r).map PathNode.key =
      (s.candidates (M.pathBound s ent slot now none) r).map PathNode.key := by
  cases r with
  | witness e =>
    simp only [State.candidates, presentSlots_erase, row_erase, List.map_map]
    rfl
  | bound b =>
    cases b with
    | parent k =>
      simp only [State.candidates, Model.pathBound, row_erase]
      split
      · simp only [show ∀ r : Row, (eraseRow r).ex = r.ex from fun _ => rfl]
        split <;> rfl
      · rfl
    | _ => rfl

theorem candidates_eraseRow (M : Model) (s : State) (ent slot : Nat) (now : Row) (r : PathRow) :
    (s.candidates (M.pathBound s ent slot (eraseRow now) none) r).map PathNode.key =
      (s.candidates (M.pathBound s ent slot now none) r).map PathNode.key := by
  cases r with
  | witness e => rfl
  | bound b => cases b <;> rfl

theorem readHolds_erase (M : Model) (s : State) (ent slot : Nat) (now : Row) (rd : Read) :
    M.readHolds (eraseS s) ent slot now none rd = M.readHolds s ent slot now none rd := by
  cases hpl : rd.place
  case along i =>
    simp only [Model.readHolds, hpl]
    split
    · exact nodesHold_key _ fun n _ => candidates_erase M s ent slot now n.row
    · rfl
  all_goals
    simp only [Model.readHolds, hpl, linkedCount_erase, row_erase, length_rows_erase, eval_eraseRow]
    try rfl

theorem readHolds_eraseRow (M : Model) (s : State) (ent slot : Nat) (now : Row) (rd : Read) :
    M.readHolds s ent slot (eraseRow now) none rd = M.readHolds s ent slot now none rd := by
  cases hpl : rd.place
  case along i =>
    simp only [Model.readHolds, hpl]
    split
    · exact nodesHold_key _ fun n _ => candidates_eraseRow M s ent slot now n.row
    · rfl
  all_goals
    simp only [Model.readHolds, hpl, linkedCount_eraseRow, eval_eraseRow]
    try rfl

theorem parentCond_erase (M : Model) (s : State) (a : Act) (k : Nat) (os : List (Option Nat)) :
    parentCond M (eraseS s) a k os = parentCond M s a k os := by
  have h1 : ∀ ent slot now, M.readHolds (eraseS s) ent slot now none =
      M.readHolds s ent slot now none := fun ent slot now => funext (readHolds_erase M s ent slot now)
  have h2 : ∀ ent slot now, M.readHolds s ent slot (eraseRow now) none =
      M.readHolds s ent slot now none := fun ent slot now => funext (readHolds_eraseRow M s ent slot now)
  unfold parentCond otherCond quantCond nowOf
  by_cases hcr : a.kind = .create
  · simp only [hcr, ↓reduceIte, h1, linkedCount_erase]
  · simp only [hcr, ↓reduceIte, row_erase, h1, h2, linkedCount_erase, linkedCount_eraseRow]

/-- The owners a `Core₂ₐ` action's row may take are those of its action without reads of other
rows. -/
theorem ownerChoices_paramAct (hc : Core2a M) {a : Act} (ha : a ∈ M.acts) {e : Ent}
    (he : M.ents[a.ent]? = some e) (s : State) :
    (paramAct a).ownerChoices e s = a.ownerChoices e s := by
  by_cases hcr : a.kind = .create
  · have hrp : ∀ k ki, (k, ki) ∈ e.keys.zipIdx → k.optional = true →
        (paramAct a).readsParent ki = a.readsParent ki := by
      intro k ki hm hopt
      apply readsParent_paramAct
      intro rd hrd hpl
      obtain ⟨key, hkey, hko⟩ := hc.createParents a ha hcr rd hrd ki hpl
      have hk : e.keys[ki]? = some k := List.mem_zipIdx_iff_getElem?.mp hm
      simp only [he, Option.bind_some, hk, Option.some.injEq] at hkey
      subst hkey
      simp [hko] at hopt
    unfold Act.ownerChoices
    simp only [hcr, show (paramAct a).kind = .create from hcr, ↓reduceIte]
    congr 1
    apply List.map_congr_left
    rintro ⟨k, ki⟩ hm
    cases hopt : k.optional
    · simp
    · simp [hrp k ki hm hopt]
  · simp [Act.ownerChoices, paramAct, hcr]

theorem post_put_erase {a : Act} (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {m : Nat}
    {e : Ent} {os : List (Option Nat)} {s : State} {k : Nat} {t : Built.State} :
    (∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) os ((eraseS s).row a.ent k),
        t = enc1 M T ((eraseS s).put a.ent k r)) ↔
      ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
        t = enc1 M T (s.put a.ent k r) := by
  rw [row_erase]
  constructor
  · rintro ⟨r', hr', rfl⟩
    obtain ⟨r, hr, rfl⟩ := (post_erase hcp _ r').mp hr'
    exact ⟨r, hr, by rw [← put_erase, enc1_erase]⟩
  · rintro ⟨r, hr, rfl⟩
    exact ⟨eraseRow r, (post_erase hcp _ _).mpr ⟨r, hr, rfl⟩, by rw [← put_erase, enc1_erase]⟩

/-- A `Core₂ₐ` action's built steps from the encoding of a state whose rows without their run
marks satisfy `Inv1`, at the bindings whose row satisfies `P`. -/
theorem act_erase2Q (hc : Base1 (M2 M) T β) (h2 : Core2a M) {s : State}
    (hI : Inv1 M T β.intMax (eraseS s)) {a : Act} {b : Action} (ha : a ∈ M.acts)
    (hab : actOk2 M T β.intMax a b = true)
    (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) (P : Nat → Bool) (t : Built.State) :
    t ∈ (T.bindings (enc1 M T s) b.params).flatMap (fun bd =>
        (T.effects b bd (enc1 M T s)).filter fun t =>
          (b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) && P (bd.getD 0 0)) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ (paramAct a).ownerChoices e s,
        (parentCond M s a k os && P k) = true ∧
        ∃ r ∈ (paramAct a).post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have h := act_step2Q hc h2 hI ha hab P t
  rw [enc1_erase] at h
  rw [h]
  replace hcp : ∀ w ∈ (paramAct a).writes, ∀ c ∈ w.choices, c.copy = none := hcp
  simp only [slots_erase, deleteOk_erase, ownerChoices_erase, parentCond_erase]
  constructor
  · rintro ⟨e, he, k, hk, hd, os, hos, hpc, r, hr, ht⟩
    exact ⟨e, he, k, hk, hd, os, hos, hpc, (post_put_erase hcp).mp ⟨r, hr, ht⟩⟩
  · rintro ⟨e, he, k, hk, hd, os, hos, hpc, r, hr, ht⟩
    exact ⟨e, he, k, hk, hd, os, hos, hpc, (post_put_erase hcp).mpr ⟨r, hr, ht⟩⟩

/-- `act_erase2Q` over all bindings. -/
theorem act_erase2 (hc : Base1 (M2 M) T β) (h2 : Core2a M) {s : State}
    (hI : Inv1 M T β.intMax (eraseS s)) {a : Act} {b : Action} (ha : a ∈ M.acts)
    (hab : actOk2 M T β.intMax a b = true)
    (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) (t : Built.State) :
    t ∈ stepOf T b (enc1 M T s) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ (paramAct a).ownerChoices e s,
        parentCond M s a k os = true ∧
        ∃ r ∈ (paramAct a).post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have h := act_erase2Q hc h2 hI ha hab hcp (fun _ => true) t
  simp only [Bool.and_true] at h
  exact h

/-- `act_erase2Q` at the bindings whose row is slot `k`. -/
theorem act_at_erase2 (hc : Base1 (M2 M) T β) (h2 : Core2a M) {s : State}
    (hI : Inv1 M T β.intMax (eraseS s)) {a : Act} {b : Action} (ha : a ∈ M.acts)
    (hab : actOk2 M T β.intMax a b = true)
    (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) (k : Nat) (t : Built.State) :
    (∃ bd ∈ T.bindings (enc1 M T s) b.params, bd.getD 0 0 = k ∧
        t ∈ (T.effects b bd (enc1 M T s)).filter fun t =>
          b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ k ∈ a.slots s ∧
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ (paramAct a).ownerChoices e s,
        parentCond M s a k os = true ∧
        ∃ r ∈ (paramAct a).post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have h := act_erase2Q hc h2 hI ha hab hcp (· == k) t
  simp only [List.mem_flatMap, List.mem_filter, Bool.and_eq_true, beq_iff_eq] at h
  constructor
  · rintro ⟨bd, hbd, hk, ht⟩
    obtain ⟨ht, hg⟩ := List.mem_filter.mp ht
    obtain ⟨e, he, k', hk', hd, os, hos, ⟨hpc, rfl⟩, r, hr, rfl⟩ := h.mp ⟨bd, hbd, ht, hg, hk⟩
    exact ⟨e, he, hk', hd, os, hos, hpc, r, hr, rfl⟩
  · rintro ⟨e, he, hk, hd, os, hos, hpc, r, hr, rfl⟩
    obtain ⟨bd, hbd, ht, hg, hk'⟩ := h.mpr ⟨e, he, k, hk, hd, os, hos, ⟨hpc, rfl⟩, r, hr, rfl⟩
    exact ⟨bd, hbd, hk', List.mem_filter.mpr ⟨ht, hg⟩⟩

end RdraIsh.Deep
