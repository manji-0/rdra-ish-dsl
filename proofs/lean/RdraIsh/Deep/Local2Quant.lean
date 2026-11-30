import RdraIsh.Deep.Local2Rows
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# A quantifier of a param read, counted alike by `Core₂ₐ`'s model and built system

docs/design/lean-deep-compile.md, "Core₂". The build writes a quantifier of a param read as an
`any`, an `all` or a `count` over the present slots of the counted entity (`quantShape`), whose
body is the link to the step's row and the quantifier's body. Each tests the number of present
rows that are linked and satisfy the body: at least one, none, or a bound. That number is the
model's `State.linkedCount`, slot by slot (`quant_count`), so the built quantifier holds iff
the model's count does (`quant_eval`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem any_count {n : Nat} {f : Nat → Bool} :
    (List.range n).any f = decide (1 ≤ ((List.range n).filter f).length) := by
  rw [Bool.eq_iff_iff, decide_eq_true_iff, List.any_eq_true, Nat.one_le_iff_ne_zero, ne_eq,
    List.length_eq_zero_iff, List.filter_eq_nil_iff]
  constructor
  · rintro ⟨j, hj, hf⟩ h
    exact h j hj hf
  · intro h
    exact Classical.byContradiction fun hn => h fun j hj hf => hn ⟨j, hj, hf⟩

theorem all_count {n : Nat} {f : Nat → Bool} :
    (List.range n).all (fun j => !f j) = (((List.range n).filter f).length == 0) := by
  rw [Bool.eq_iff_iff, List.all_eq_true, beq_iff_eq, List.length_eq_zero_iff,
    List.filter_eq_nil_iff]
  simp

theorem count_congr {n : Nat} {f g : Nat → Bool} (h : ∀ j < n, f j = g j) :
    ((List.range n).filter f).length = ((List.range n).filter g).length := by
  rw [List.filter_congr (fun j hj => h j (List.mem_range.mp hj))]

theorem ordered_ge (c n : Nat) : Built.ordered (compare c n) .ge = decide (n ≤ c) := by
  simp only [Built.ordered]
  rcases Nat.lt_trichotomy c n with h | rfl | h
  · simp [Nat.compare_eq_lt.mpr h, Nat.not_le.mpr h]
  · simp
  · simp [Nat.compare_eq_gt.mpr h, Nat.le_of_lt h]

theorem ordered_le (c n : Nat) : Built.ordered (compare c n) .le = decide (c ≤ n) := by
  simp only [Built.ordered]
  rcases Nat.lt_trichotomy c n with h | rfl | h
  · simp [Nat.compare_eq_lt.mpr h, Nat.le_of_lt h]
  · simp
  · simp [Nat.compare_eq_gt.mpr h, Nat.not_le.mpr h]

theorem ordered_eq (c n : Nat) : Built.ordered (compare c n) .eq = (c == n) := by
  simp only [Built.ordered]
  rcases Nat.lt_trichotomy c n with h | rfl | h
  · simp [Nat.compare_eq_lt.mpr h, Nat.ne_of_lt h]
  · simp
  · simp [Nat.compare_eq_gt.mpr h, Nat.ne_of_gt h]

/-- The link of a built quantifier, at counted slot `j`: none links every row. -/
def linkEval (T : TS) (S t : Built.State) (bd : List Nat) (link : Option Nat) (j : Nat) : Bool :=
  match link with
  | none => true
  | some ov => T.eval S t bd [j] (.cmp (.slot ov (.bound 0)) .eq (.index (.param 0)))

/-- A built quantifier, as the number of present slots linked to the row whose body holds. -/
theorem quantShape_eval {g : Built.Pred} {kind : QKind} {qb : Nat} {link : Option Nat}
    {rest : List Built.Pred} (h : quantShape g = some (kind, qb, link, rest))
    (S t : Built.State) (bd : List Nat) :
    let c := ((List.range ((T.ent? qb).map (·.slots) |>.getD 0)).filter fun j =>
      T.present S qb j && (linkEval T S t bd link j && rest.all fun p => T.eval S t bd [j] p)).length
    T.eval S t bd [] g = match kind with
      | .any => decide (1 ≤ c)
      | .all => c == 0
      | .count op n => Built.ordered (compare c n) op := by
  intro c
  unfold quantShape at h
  split at h <;> (try cases h)
  all_goals first
    | (simp only [TS.eval, List.nil_append, c]
       rw [any_count]
       congr
       funext j
       simp [linkEval, TS.eval]; done)
    | (simp only [TS.eval, List.nil_append, c]
       rw [← all_count]
       congr
       funext j
       simp [linkEval, TS.eval]; done)
    | (simp only [TS.eval, List.nil_append, c]
       congr
       funext j
       simp [linkEval, TS.eval]; done)

/-- A quantifier of a param read and the built quantifier the check paired with it hold alike
on `enc1 s` at slot `k`: slot by slot, the built body holds on a present slot iff the row is
linked to slot `k` and satisfies the quantifier's body, so the two count the same rows. -/
theorem quant_eval (hc : Base1 (M2 M) T β) {s : State} (hI : Inv1 M T β.intMax s)
    {q : Quant} {g : Built.Pred} (hm : readsQuantAs M T β.intMax q g = true)
    (t : Built.State) (bd : List Nat) {k : Nat} (hbd : bd.getD 0 0 = k) (row : Row) :
    T.eval (enc1 M T s) t bd [] g = q.count.ok (s.linkedCount q k row) := by
  unfold readsQuantAs at hm
  cases hs : quantShape g with
  | none => simp [hs] at hm
  | some x =>
  obtain ⟨kind, qb, link, rest⟩ := x
  simp only [hs] at hm
  cases hqe : M.ents[q.ent]? with
  | none => simp [hqe] at hm
  | some qe =>
  cases hqb : bent M T q.ent with
  | none => simp [hqe, hqb] at hm
  | some qb' =>
  cases hqen : T.ent? qb' with
  | none => simp [hqe, hqb, hqen] at hm
  | some qen =>
  simp only [hqe, hqb, hqen, Bool.and_eq_true, beq_iff_eq] at hm
  obtain ⟨hcount, ⟨⟨⟨rfl, hloc⟩, hlink⟩, hvals⟩⟩ := hm
  have hmq : ment M T qb = some q.ent := ment_of_bent hc.mnames hqb
  have hlen := (hI qb qen q.ent qe hqen hmq hqe).2.1
  -- The link, slot by slot.
  have hl : ∀ j, j < qen.slots → linkEval T (enc1 M T s) t bd link j =
      match q.linked with
      | .down kk => (s.row q.ent j).owners.getD kk none == some k
      | .up kk => row.owners.getD kk none == some j
      | .every => true := by
    intro j hj
    cases hql : q.linked with
    | every =>
      cases link with
      | none => rfl
      | some ov => simp [hql] at hlink
    | up kk => simp [hql] at hlink
    | down kk =>
      cases link with
      | none => simp [hql] at hlink
      | some ov =>
        simp only [hql] at hlink
        cases hkey : qe.keys[kk]? with
        | none => simp [hkey] at hlink
        | some key =>
        cases hpb : bent M T key.parent with
        | none => simp [hkey, hpb] at hlink
        | some pb =>
        simp only [hkey, hpb, beq_iff_eq] at hlink
        obtain ⟨x, hx, hdom, hown⟩ := owner_cmp hc hI hqe hqb hqen hkey hpb hlink hj
        simp only [linkEval, TS.eval, TS.operand, TS.slotAt, hbd, hx, Option.map_some, hdom,
          compareOps, List.getD_cons_zero]
        exact hown k
  -- The count.
  have hcnt : ((List.range qen.slots).filter fun j => T.present (enc1 M T s) qb j &&
      (linkEval T (enc1 M T s) t bd link j && rest.all fun p => T.eval (enc1 M T s) t bd [j] p)).length =
      s.linkedCount q k row := by
    unfold State.linkedCount
    rw [hlen]
    apply count_congr
    intro j hj
    rw [present_enc1 hc hI hqe hqb hqen hj, hl j hj]
    dsimp only
    cases hp : (s.row q.ent j).ex == .present
    · simp only [Bool.false_and]
    · have hjp : (s.row q.ent j).ex = .present := by simpa using hp
      have hr := rest_iff hc hI hqe hqb hqen hloc
        (rd := { place := .param, body := q.body, quants := [] }) hvals t bd hj hjp
      have hr' : (rest.all fun p => T.eval (enc1 M T s) t bd [j] p) = q.body.eval (s.row q.ent j) := by
        rw [Bool.eq_iff_iff, List.all_eq_true]
        exact hr
      rw [hr']
      simp only [Bool.true_and]
      exact Bool.and_comm _ _
  rw [quantShape_eval hs]
  simp only [hqen, Option.map_some, Option.getD_some]
  rw [hcnt]
  cases kind with
  | any => cases hq : q.count <;> simp_all [countAs, Count.ok]
  | all => cases hq : q.count <;> simp_all [countAs, Count.ok]
  | count op n =>
    cases hq : q.count <;> cases op <;> simp_all [countAs, Count.ok, ordered_ge, ordered_le, ordered_eq]

end RdraIsh.Deep
