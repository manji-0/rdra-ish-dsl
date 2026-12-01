import RdraIsh.Deep.Local3Model
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# A step that creates a row and moves an existing child to it

docs/theory/local-check-two-rows.md, shape (R). A two-entity step whose main row is created and
whose other row, an existing child, is updated and takes the created row as its owner on its key
(`Act.starts2`). The split model has no step that changes an owner, so the step is its parent's
create, then its child's update, both of `M3`, and then the move of the child's owner
(`moveRow`), which the built step's assignment of the child's owner var from the parent's param
writes.
-/

namespace RdraIsh.Deep

/-- Row `r` with its owner on key `k` moved to slot `i`. -/
def moveRow (r : Row) (k i : Nat) : Row := { r with owners := r.owners.set k (some i) }

theorem mem_post2R {a : Act} {o : Other} {m : Nat} {e eo : Ent}
    {holds2 : Row → Row → Guard → Bool} {holds1 holdsC : Row → Guard → Bool}
    {pv1 pv2 : Row → Nat → Nat → Option Val} {os oos : List (Option Nat)} {i j : Nat} {r ro : Row}
    {k : Nat} (hk : a.kind = .create) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none)
    (hou : o.kind = .update) (hcpo : ∀ w ∈ o.writes, ∀ c ∈ w.choices, c.copy = none)
    (hh2 : ∀ x y, ∀ w ∈ o.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g → holds2 x y g = holdsC y g)
    (hl : o.link = .parentOf k) (hh : ∀ x y, ∀ g ∈ Act.guards a, holds2 x y g = holds1 x g)
    (n1 n2 : Row) :
    (n1, n2) ∈ a.post2 o m e eo holds2 pv1 pv2 os oos i j r ro ↔
      n1 ∈ a.post m e holds1 pv1 os r ∧
      ∃ q ∈ product (writeOpts .update o.writes m eo ro ro pv2),
        (q.all fun z => (z.2.2.map (holdsC ro)).getD true) = true ∧
        n2 = moveRow (pickRow ro q) k i := by
  have hkd : a.kind ≠ .delete := by rw [hk]; decide
  rw [mem_post_nc hkd hcp]
  have hstart : a.starts2 o e eo os oos i j r ro = (startRow a.kind e os r, moveRow ro k i) := by
    unfold Act.starts2
    simp only [hl, hk, hou, startRow, decide_true, Bool.true_or, ↓reduceIte]
    rfl
  have ho1 : (writeOpts a.kind a.writes m e r (a.starts2 o e eo os oos i j r ro).1 pv1).map
      (fun (c, x) => ((true, c), x)) =
        tagOpts true (writeOpts a.kind a.writes m e r (startRow a.kind e os r) pv1) := by
    rw [hstart]; rfl
  have ho2 : (writeOpts o.kind o.writes m eo ro (a.starts2 o e eo os oos i j r ro).2 pv2).map
      (fun (c, x) => ((false, c), x)) = tagOpts false (writeOpts .update o.writes m eo ro ro pv2) := by
    rw [hstart, hou, writeOpts_read (start' := ro) (pv' := pv2) hcpo]; rfl
  have hrows : ∀ p q, a.rows2 o (a.starts2 o e eo os oos i j r ro)
      (tagPick true p ++ tagPick false q) =
        (pickRow (startRow a.kind e os r) p, moveRow (pickRow ro q) k i) := by
    intro p q
    rw [hstart]
    unfold Act.rows2
    dsimp only
    rw [if_neg hkd, if_neg (by rw [hou]; decide), List.foldl_append, List.foldl_append]
    rw [set_tagged true p, set_skip (side := false) (other := true) (by decide),
      set_skip (side := true) (other := false) (by decide), set_tagged false q]
    rfl
  have hguards : ∀ p ∈ product (writeOpts a.kind a.writes m e r (startRow a.kind e os r) pv1),
      ∀ q ∈ product (writeOpts .update o.writes m eo ro ro pv2), ∀ x y,
      ((tagPick true p ++ tagPick false q).all fun z => (z.2.2.map (holds2 x y)).getD true) =
        ((p.all fun z => (z.2.2.map (holds1 x)).getD true) &&
          (q.all fun z => (z.2.2.map (holdsC y)).getD true)) := by
    intro p hp q hq x y
    rw [List.all_append]
    congr 1
    · simp only [tagPick, List.all_map, Function.comp_def]
      apply all_congr_mem'
      intro z hz
      cases hg : z.2.2 with
      | none => rfl
      | some g =>
        obtain ⟨w, hw, c, hc, hcg⟩ := writeOpts_guard hp z hz g hg
        have hgm : g ∈ Act.guards a := by
          simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap]
          exact Or.inr ⟨w, hw, c, hc, hcg⟩
        simp only [Option.map_some, Option.getD_some, hh x y g hgm]
    · simp only [tagPick, List.all_map, Function.comp_def]
      apply all_congr_mem'
      intro z hz
      cases hg : z.2.2 with
      | none => rfl
      | some g =>
        obtain ⟨w, hw, c, hc, hcg⟩ := writeOpts_guard hq z hz g hg
        simp only [Option.map_some, Option.getD_some, hh2 x y w hw c hc g hcg]
  have hga : ∀ x y, holds2 x y a.guard = holds1 x a.guard := fun x y =>
    hh x y a.guard (List.mem_cons_self ..)
  unfold Act.post2
  simp only []
  rw [ho1, ho2, product2_append, product2_tag, product2_tag]
  simp only [List.mem_filterMap, List.mem_flatMap, List.mem_map]
  constructor
  · rintro ⟨pick, ⟨_, ⟨p, hp, rfl⟩, _, ⟨q, hq, rfl⟩, rfl⟩, hn⟩
    rw [hrows, hguards p hp q hq, hga] at hn
    simp only [Option.ite_none_right_eq_some, Option.some.injEq, Prod.mk.injEq,
      Bool.and_eq_true] at hn
    obtain ⟨⟨hg, hpg, hqg⟩, rfl, rfl⟩ := hn
    refine ⟨⟨p, hp, by simpa [readRow] using hg, by simpa [readRow] using hpg, rfl⟩, q, hq,
      by simpa [hou] using hqg, rfl⟩
  · rintro ⟨⟨p, hp, hg, hpg, rfl⟩, q, hq, hqg, rfl⟩
    refine ⟨_, ⟨_, ⟨p, hp, rfl⟩, _, ⟨q, hq, rfl⟩, rfl⟩, ?_⟩
    rw [hrows, hguards p hp q hq, hga]
    simp only [readRow] at hg hpg
    simp [Option.ite_none_right_eq_some, hg, hpg, hqg, hou]

/-- A create of the parent reads no parent of its own: its keys are `.optional()`. -/
theorem readsParent_mainR {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActR M a o k eo)
    {e : Ent} (he : M.ents[a.ent]? = some e) (ki : Nat) : a.readsParent ki = false := by
  have hmain := mainAct_mem ha h.other
  have hopt := h.keys e he
  simp only [Act.readsParent, Bool.or_eq_false_iff, List.any_eq_false]
  refine ⟨fun rd hrd hpl => ?_, fun w hw hw' => ?_⟩
  · have hpl' : rd.place = .parent ki := by simpa using hpl
    obtain ⟨key, hkey, hko⟩ := h3.createParents (mainAct a) hmain h.kind rd
      (List.mem_filter.mpr ⟨hrd, by simp [hpl']⟩) ki hpl'
    have hkey' : e.keys[ki]? = some key := by
      simpa [M3, mainAct, he] using hkey
    have := hopt key (List.mem_of_getElem? hkey')
    rw [hko] at this; cases this
  · simp only [List.any_eq_true] at hw'
    obtain ⟨c, hc, hc'⟩ := hw'
    rw [h3.copies (mainAct a) hmain w hw c hc] at hc'
    simp only [Bool.or_false] at hc'
    cases hg : c.guard with
    | none => rw [hg] at hc'; cases hc'
    | some g =>
      rw [hg] at hc'
      simp only [Option.map_some, Option.getD_some, List.any_eq_true, beq_iff_eq] at hc'
      obtain ⟨rd, hrd, hpl⟩ := hc'
      have := (h3.choiceGuards (mainAct a) hmain w hw c hc g hg rd hrd).1
      rw [hpl] at this; cases this

/-- The main row's owners: its base owners, which an update keeps and a create of a row without
mandatory keys takes. -/
theorem main_ownersR {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActR M a o k eo) {e : Ent}
    (he : M.ents[a.ent]? = some e) (s : State) :
    ownerChoicesSkip a.kind e s none a.readsParent = [e.baseOwners] := by
  have hopt := h.keys e he
  unfold ownerChoicesSkip
  simp only [h.kind, ↓reduceIte]
  rw [show e.baseOwners = (e.keys.zipIdx.map fun (x : Key × Nat) => x.1.base) by
    rw [show (e.keys.zipIdx.map fun (x : Key × Nat) => x.1.base) =
        (e.keys.zipIdx.map Prod.fst).map Key.base by rw [List.map_map]; rfl,
      List.zipIdx_map_fst]
    rfl]
  apply cartesian_single
  rintro ⟨kk, ki⟩ hm
  have hkk := List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp hm)
  simp [hopt kk hkk, readsParent_mainR h3 ha h he ki]

/-- The model's two-entity step of `Core₃ₐ` that creates a row and moves an existing child to it is
the create of its parent's part, then the update of its child's part, a child unlinked under
`.optional()`, each where its guards hold, and then the move of the child's owner to the created
row. -/
theorem succ2_splitR {M : Model} {m : Nat} {s : State} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActR M a o k eo) (ja : Nat) (t : State) :
    (∃ l, (l, t) ∈ M.succ2 m s a ja o) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ i ∈ a.slots s,
        parentCond M s (mainAct a) i e.baseOwners = true ∧
        ∃ r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i),
        ∃ j ∈ (childAct a o).slots s,
          (M.keyOptional o.ent k = true → (s.row o.ent j).owners.getD k none = none) ∧
        ∃ r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j),
          t = (s.put a.ent i r1).put o.ent j (moveRow r2 k i) := by
  have hmain := mainAct_mem ha h.other
  have hchildm := childAct_mem ha h.other
  have hccp := h3.copies (childAct a o) hchildm
  have hcpo : ∀ w ∈ o.writes, ∀ c ∈ w.choices, c.copy = none := by
    intro w hw c hc
    exact hccp _ (List.mem_map_of_mem hw) { c with guard := c.guard.map otherToParam }
      (List.mem_map.mpr ⟨c, hc, rfl⟩)
  have hchild : ∀ j r2, r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
      eo.baseOwners (s.row o.ent j) ↔
        (∃ q ∈ product (writeOpts .update o.writes m eo (s.row o.ent j) (s.row o.ent j)
          (M.parentVal s o.ent)),
          (q.all fun z => (z.2.2.map (rowHolds (s.row o.ent j))).getD true) = true ∧
          r2 = pickRow (s.row o.ent j) q) ∧ rowHolds (s.row o.ent j) (otherReads a) = true :=
    fun j r2 => child_post h.okind hccp r2
  have hmpost : ∀ e i r1, (r1 ∈ (mainAct a).post m e (M.guardHolds s a.ent i none)
      (M.parentVal s a.ent) e.baseOwners (s.row a.ent i) ↔
      parentCond M s (mainAct a) i e.baseOwners = true ∧
        r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
          (s.row a.ent i)) := by
    intro e i r1
    have := post_core2a (m := m) (s := s) h3 hmain e i e.baseOwners
    change r1 ∈ (mainAct a).post m e ((M3 M).guardHolds s (mainAct a).ent i none)
      ((M3 M).parentVal s (mainAct a).ent) e.baseOwners (s.row (mainAct a).ent i) ↔
      parentCond (M3 M) s (mainAct a) i e.baseOwners = true ∧
        r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
          (s.row (mainAct a).ent i)
    rw [this]
    split <;> simp_all
  have hguards : ∀ g ∈ Act.guards (mainAct a), ∀ rd ∈ g, rd.place ≠ .other := by
    intro g hg rd hrd
    simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap] at hg
    rcases hg with rfl | ⟨w, hw, c, hc, hcg⟩
    · simpa using (List.mem_filter.mp hrd).2
    · rw [(h3.choiceGuards (mainAct a) hmain w hw c hc g hcg rd hrd).1]
      decide
  have hpost2 : ∀ e i j r1 r2,
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
          (M.parentVal s a.ent) (M.parentVal s o.ent) e.baseOwners eo.baseOwners i j
          (s.row a.ent i) (s.row o.ent j) ↔
        (parentCond M s (mainAct a) i e.baseOwners = true ∧
          r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i)) ∧
        ∃ r2' ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j), r2 = moveRow r2' k i := by
    intro e i j r1 r2
    rw [mem_post2_other (holdsO := fun y => rowHolds y (otherReads a))
      (fun x y => guardHolds_split M s a.ent i j x y h.otherQ),
      mem_post2R (a := mainAct a) (holds1 := M.guardHolds s a.ent i none) (holdsC := rowHolds)
      h.kind (h3.copies (mainAct a) hmain) h.okind hcpo
      (fun x y w hw c hc g hg => guardHolds_other_row M s a.ent i j x y (h.guards w hw c hc g hg))
      h.link
      (fun x y g hg => guardHolds_noOther M s a.ent i _ x (hguards g hg)), hmpost e i r1]
    simp only [readRow, h.okind, reduceCtorEq, ↓reduceIte]
    constructor
    · rintro ⟨⟨hm, q, hq, hqg, rfl⟩, ho⟩
      exact ⟨hm, _, (hchild j _).mpr ⟨⟨q, hq, hqg, rfl⟩, ho⟩, rfl⟩
    · rintro ⟨hm, r2', hr2', rfl⟩
      obtain ⟨⟨q, hq, hqg, rfl⟩, ho⟩ := (hchild j r2').mp hr2'
      exact ⟨⟨hm, q, hq, hqg, rfl⟩, ho⟩
  unfold Model.succ2
  rw [h.oent]
  cases he : M.ents[a.ent]? with
  | none => simp
  | some e =>
    have hsu : ownerChoicesSkip .create e s none a.readsParent = [e.baseOwners] := by
      rw [← h.kind]; exact main_ownersR h3 ha h he s
    have hso : ownerChoicesSkip .update eo s (some k) = [eo.baseOwners] := by
      simp [ownerChoicesSkip]
    simp only [Model.linkOk, h.link, childOk, h.okind, h.kind, ↓reduceIte, reduceCtorEq,
      decide_false, decide_true, Bool.false_and, Bool.or_false, Bool.true_or,
      hso, hsu, List.mem_flatMap, List.mem_map, List.mem_singleton, exists_eq_left,
      Option.some.injEq, exists_eq_left']
    have hsl : Kind.update.slots o.ent s = (childAct a o).slots s := by
      simp only [Kind.slots, Act.slots, childAct, h.okind]
    rw [hsl]
    constructor
    · rintro ⟨l, i, hi, j, hj, hm⟩
      split at hm
      · simp at hm
      rename_i hown
      simp only [Bool.not_eq_true, Bool.not_eq_false] at hown
      simp only [hsu, hso, List.flatMap_cons, List.flatMap_nil, List.append_nil,
        List.mem_map] at hm
      obtain ⟨⟨r1, r2⟩, hp, heq⟩ := hm
      obtain ⟨⟨hpc, hr1⟩, r2', hr2', rfl⟩ := (hpost2 e i j r1 r2).mp hp
      simp only [Prod.mk.injEq] at heq
      exact ⟨i, hi, hpc, r1, hr1, j, hj, by simpa using hown, r2', hr2', heq.2.symm⟩
    · rintro ⟨i, hi, hpc, r1, hr1, j, hj, hown, r2, hr2, rfl⟩
      refine ⟨{ act := ja, slot := i, slot2 := some j }, i, hi, j, hj, ?_⟩
      rw [if_neg (by simpa using hown)]
      simp only [hsu, hso, List.flatMap_cons, List.flatMap_nil, List.append_nil, List.mem_map]
      exact ⟨(r1, moveRow r2 k i), (hpost2 e i j r1 _).mpr ⟨⟨hpc, hr1⟩, r2, hr2, rfl⟩, rfl⟩

/-- A create of the parent reads no parent of its own: its keys are `.optional()`. -/
theorem readsParent_mainO {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActO M a o k eo) (hcr : a.kind = .create)
    {e : Ent} (he : M.ents[a.ent]? = some e) (ki : Nat) : a.readsParent ki = false := by
  have hmain := mainAct_mem ha h.other
  have hopt := h.keys hcr e he
  simp only [Act.readsParent, Bool.or_eq_false_iff, List.any_eq_false]
  refine ⟨fun rd hrd hpl => ?_, fun w hw hw' => ?_⟩
  · have hpl' : rd.place = .parent ki := by simpa using hpl
    obtain ⟨key, hkey, hko⟩ := h3.createParents (mainAct a) hmain hcr rd
      (List.mem_filter.mpr ⟨hrd, by simp [hpl']⟩) ki hpl'
    have hkey' : e.keys[ki]? = some key := by
      simpa [M3, mainAct, he] using hkey
    have := hopt key (List.mem_of_getElem? hkey')
    rw [hko] at this; cases this
  · simp only [List.any_eq_true] at hw'
    obtain ⟨c, hc, hc'⟩ := hw'
    rw [h3.copies (mainAct a) hmain w hw c hc] at hc'
    simp only [Bool.or_false] at hc'
    cases hg : c.guard with
    | none => rw [hg] at hc'; cases hc'
    | some g =>
      rw [hg] at hc'
      simp only [Option.map_some, Option.getD_some, List.any_eq_true, beq_iff_eq] at hc'
      obtain ⟨rd, hrd, hpl⟩ := hc'
      have := (h3.choiceGuards (mainAct a) hmain w hw c hc g hg rd hrd).1
      rw [hpl] at this; cases this

/-- The main row's owners: its base owners, which an update keeps and a create of a row without
mandatory keys takes. -/
theorem main_ownersO {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActO M a o k eo) {e : Ent}
    (he : M.ents[a.ent]? = some e) (s : State) :
    ownerChoicesSkip a.kind e s none a.readsParent = [e.baseOwners] := by
  rcases h.kind with hu | hcr
  · simp [ownerChoicesSkip, hu]
  · have hopt := h.keys hcr e he
    unfold ownerChoicesSkip
    simp only [hcr, ↓reduceIte]
    rw [show e.baseOwners = (e.keys.zipIdx.map fun (x : Key × Nat) => x.1.base) by
      rw [show (e.keys.zipIdx.map fun (x : Key × Nat) => x.1.base) =
          (e.keys.zipIdx.map Prod.fst).map Key.base by rw [List.map_map]; rfl,
        List.zipIdx_map_fst]
      rfl]
    apply cartesian_single
    rintro ⟨kk, ki⟩ hm
    have hkk := List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp hm)
    simp [hopt kk hkk, readsParent_mainO h3 ha h hcr he ki]

theorem ownersOf_mainO {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h : TwoActO M a o k eo) {e : Ent} (he : M.ents[a.ent]? = some e) :
    ownersOf (mainAct a) e [] = e.baseOwners := by
  rcases h.kind with hu | hcr
  · simp [ownersOf, mainAct, hu]
  · simp only [ownersOf, mainAct, hcr, ↓reduceIte]
    exact fill_optional e.keys [] (h.keys hcr e he)

theorem expr_eval_moveRow (r : Row) (k i : Nat) :
    ∀ e : Expr, e.eval (moveRow r k i) = e.eval r
  | .atom a => rfl
  | .not e => by simp only [Expr.eval, expr_eval_moveRow r k i e]
  | .and a b => by simp only [Expr.eval, expr_eval_moveRow r k i a, expr_eval_moveRow r k i b]
  | .or a b => by simp only [Expr.eval, expr_eval_moveRow r k i a, expr_eval_moveRow r k i b]
  | .tt => rfl

/-- A row's guard reads its values alone, not its owners. -/
theorem rowHolds_moveRow (r : Row) (k i : Nat) (g : Guard) :
    rowHolds (moveRow r k i) g = rowHolds r g := by
  simp only [rowHolds, expr_eval_moveRow]

/-- The model's two-entity step of `Core₃ₐ` that creates a child on an `.optional()` key is the
update or create of its parent's part, then the create of its child's part unlinked, each where
its guards hold, and then the move of the child's owner to the parent's row. -/
theorem succ2_splitO {M : Model} {m : Nat} {s : State} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActO M a o k eo) (ja : Nat) (t : State) :
    (∃ l, (l, t) ∈ M.succ2 m s a ja o) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ i ∈ a.slots s,
        parentCond M s (mainAct a) i e.baseOwners = true ∧
        ∃ r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i),
        ∃ j ∈ (childAct a o).slots s,
        ∃ r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j),
          t = (s.put a.ent i r1).put o.ent j (moveRow r2 k i) := by
  have hmain := mainAct_mem ha h.other
  have hchild : ∀ j r2, r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
      eo.baseOwners (s.row o.ent j) ↔
        (∃ q ∈ product (forksOf eo []), r2 = createdRow eo eo.baseOwners q) ∧
          rowHolds r2 (otherReads a) = true := by
    intro j r2
    rw [mem_post_childG (c := paramAct (childAct a o)) (by simp [paramAct, childAct, h.okind])
      (by simp [paramAct, childAct, h.owrites, childWrites]), rowHolds_childAct]
    rfl
  have hmpost : ∀ e i r1, (r1 ∈ (mainAct a).post m e (M.guardHolds s a.ent i none)
      (M.parentVal s a.ent)
      e.baseOwners (s.row a.ent i) ↔
      parentCond M s (mainAct a) i e.baseOwners = true ∧
        r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
          (s.row a.ent i)) := by
    intro e i r1
    have := post_core2a (m := m) (s := s) h3 hmain e i e.baseOwners
    change r1 ∈ (mainAct a).post m e ((M3 M).guardHolds s (mainAct a).ent i none)
      ((M3 M).parentVal s (mainAct a).ent) e.baseOwners (s.row (mainAct a).ent i) ↔
      parentCond (M3 M) s (mainAct a) i e.baseOwners = true ∧
        r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
          (s.row (mainAct a).ent i)
    rw [this]
    split <;> simp_all
  have hguards : ∀ g ∈ Act.guards (mainAct a), ∀ rd ∈ g, rd.place ≠ .other := by
    intro g hg rd hrd
    simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap] at hg
    rcases hg with rfl | ⟨w, hw, c, hc, hcg⟩
    · simpa using (List.mem_filter.mp hrd).2
    · rw [(h3.choiceGuards (mainAct a) hmain w hw c hc g hcg rd hrd).1]
      decide
  have hkd : a.kind ≠ .delete := by rcases h.kind with h' | h' <;> rw [h'] <;> decide
  have hpost2 : ∀ e i j r1 r2,
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
          (M.parentVal s a.ent) (M.parentVal s o.ent) e.baseOwners eo.baseOwners i j
          (s.row a.ent i) (s.row o.ent j) ↔
        (parentCond M s (mainAct a) i e.baseOwners = true ∧
          r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i)) ∧
        ∃ r2' ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j), r2 = moveRow r2' k i := by
    intro e i j r1 r2
    rw [mem_post2_other (holdsO := fun y => rowHolds y (otherReads a))
      (fun x y => guardHolds_split M s a.ent i j x y h.otherQ),
      mem_post2 (a := mainAct a) (holds1 := M.guardHolds s a.ent i none) hkd
      (h3.copies (mainAct a) hmain) h.okind h.owrites h.link
      (fun x y g hg => guardHolds_noOther M s a.ent i _ x (hguards g hg)), hmpost e i r1]
    simp only [readRow, h.okind, ↓reduceIte]
    constructor
    · rintro ⟨⟨hm, q, hq, rfl⟩, ho⟩
      refine ⟨hm, createdRow eo eo.baseOwners q, (hchild j _).mpr ⟨⟨q, hq, rfl⟩, ?_⟩, rfl⟩
      rw [← rowHolds_moveRow _ k i]; exact ho
    · rintro ⟨hm, r2', hr2', rfl⟩
      obtain ⟨⟨q, hq, rfl⟩, ho⟩ := (hchild j r2').mp hr2'
      exact ⟨⟨hm, q, hq, rfl⟩, by rw [rowHolds_moveRow]; exact ho⟩
  have hopt' : ∀ ki kk, eo.keys[ki]? = some kk → ki ≠ k → kk.optional = true :=
    fun ki kk hkk _ => h.opt kk (List.mem_of_getElem? hkk)
  unfold Model.succ2
  rw [h.oent]
  cases he : M.ents[a.ent]? with
  | none => simp
  | some e =>
    have hso := skip_owners (s := s) hopt'
    have hsu := main_ownersO h3 ha h he s
    simp only [Model.linkOk, h.link, childOk, h.okind, hkd, ↓reduceIte, Bool.not_true,
      reduceCtorEq, decide_false, Bool.false_and, Bool.or_false, Bool.false_eq_true,
      hso, hsu, List.mem_flatMap, List.mem_map, List.mem_singleton, exists_eq_left,
      Option.some.injEq, exists_eq_left']
    have hsl : Kind.create.slots o.ent s = (childAct a o).slots s := by
      simp only [Kind.slots, Act.slots, childAct, h.okind]
    rw [hsl]
    constructor
    · rintro ⟨l, i, hi, j, hj, ⟨r1, r2⟩, hp, heq⟩
      obtain ⟨⟨hpc, hr1⟩, r2', hr2', rfl⟩ := (hpost2 e i j r1 r2).mp hp
      simp only [Prod.mk.injEq] at heq
      exact ⟨i, hi, hpc, r1, hr1, j, hj, r2', hr2', heq.2.symm⟩
    · rintro ⟨i, hi, hpc, r1, hr1, j, hj, r2, hr2, rfl⟩
      exact ⟨_, i, hi, j, hj, (r1, moveRow r2 k i), (hpost2 e i j r1 _).mpr ⟨⟨hpc, hr1⟩, r2, hr2, rfl⟩,
        rfl⟩

end RdraIsh.Deep
