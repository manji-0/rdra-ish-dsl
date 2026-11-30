import RdraIsh.Deep.Local3Bind
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The model's two-entity step as two one-row steps

docs/design/lean-deep-compile.md, "Core₃". A two-entity step of `Core₃ₐ` (an update of a row
that creates a child naming it, `twoOk`) forks its two rows apart (`mem_post2`): the update's
successors are those of the update alone (`mainAct`), the child's those of a create of it
(`childAct`) with the updated row as its owner.
-/

namespace RdraIsh.Deep

/-! ## Picks of two rows -/

theorem product2_append :
    ∀ (xs ys : List ((Bool × Nat) × List (Val × Option Guard))),
      product2 (xs ++ ys) = (product2 xs).flatMap fun p => (product2 ys).map (p ++ ·)
  | [], ys => by simp [product2]
  | (tag, opts) :: xs, ys => by
    simp only [List.cons_append, product2, product2_append xs ys, List.flatMap_assoc,
      List.map_flatMap, List.flatMap_map, List.map_map]
    rfl

/-- A row's options tagged with its side. -/
def tagOpts (side : Bool) (opts : List (Nat × List (Val × Option Guard))) :
    List ((Bool × Nat) × List (Val × Option Guard)) :=
  opts.map fun (c, x) => ((side, c), x)

def tagPick (side : Bool) (pick : List (Nat × Val × Option Guard)) :
    List ((Bool × Nat) × Val × Option Guard) :=
  pick.map fun (c, v, g) => ((side, c), v, g)

theorem product2_tag (side : Bool) :
    ∀ (opts : List (Nat × List (Val × Option Guard))),
      product2 (tagOpts side opts) = (product opts).map (tagPick side)
  | [] => rfl
  | (c, xs) :: opts => by
    simp only [tagOpts, List.map_cons, product2, product]
    rw [show (opts.map fun (c, x) => ((side, c), x)) = tagOpts side opts from rfl,
      product2_tag side opts]
    simp [List.map_flatMap, Function.comp_def, tagPick]

theorem set_tagged (side : Bool) :
    ∀ (p : List (Nat × Val × Option Guard)) (vs : List Val),
      (tagPick side p).foldl (fun vs ((t, c), v, _) => if t == side then vs.set c v else vs) vs =
        p.foldl (fun vs (c, v, _) => vs.set c v) vs
  | [], _ => rfl
  | (c, v, g) :: p, vs => by
    simp only [tagPick, List.map_cons, List.foldl_cons, beq_self_eq_true, ↓reduceIte]
    exact set_tagged side p _

theorem set_skip {side other : Bool} (h : side ≠ other) :
    ∀ (p : List (Nat × Val × Option Guard)) (vs : List Val),
      (tagPick side p).foldl (fun vs ((t, c), v, _) => if t == other then vs.set c v else vs) vs = vs
  | [], _ => rfl
  | (c, v, g) :: p, vs => by
    have hne : (side == other) = false := by simpa using h
    simp only [tagPick, List.map_cons, List.foldl_cons, hne, Bool.false_eq_true, ↓reduceIte]
    exact set_skip h p vs

/-! ## The successor rows -/

/-- How a write reads, from row `r` before the step. -/
def readOn (r : Row) (pv : Row → Nat → Nat → Option Val) : Src → Option Val
  | .own c => some (r.get c)
  | .parent k c => pv r k c

/-- The options of an update's writes, read on its row. -/
def updOpts (a : Act) (m : Nat) (e : Ent) (r : Row) (pv : Row → Nat → Nat → Option Val) :
    List (Nat × List (Val × Option Guard)) :=
  a.writes.map fun w => (w.col, w.options m e.cols r (readOn r pv))

/-- A created row's forks over the variation columns no write names. -/
def forksOf (e : Ent) (ws : List Write) : List (Nat × List (Val × Option Guard)) :=
  (e.cols.zipIdx.filter fun (c, ci) =>
    c.variationValues.isSome && !(ws.any (·.col == ci))).map fun (c, ci) =>
    (ci, (c.variationValues.getD []).map fun v => (v, (none : Option Guard)))

theorem product_all {P : Nat × Val × Option Guard → Prop} :
    ∀ {opts : List (Nat × List (Val × Option Guard))},
      (∀ o ∈ opts, ∀ y ∈ o.2, P (o.1, y)) → ∀ p ∈ product opts, ∀ x ∈ p, P x
  | [], _, p, hp, x, hx => by simp [product] at hp; subst hp; simp at hx
  | (c, xs) :: opts, h, p, hp, x, hx => by
    simp only [product, List.mem_flatMap, List.mem_map] at hp
    obtain ⟨⟨v, g⟩, hy, tail, htail, rfl⟩ := hp
    rcases List.mem_cons.mp hx with rfl | hx
    · exact h (c, xs) (List.mem_cons_self ..) (v, g) hy
    · exact product_all (fun o ho y hy => h o (List.mem_cons_of_mem _ ho) y hy) tail htail x hx

theorem forks_none {e : Ent} {ws : List Write} {p : List (Nat × Val × Option Guard)}
    (hp : p ∈ product (forksOf e ws)) : ∀ x ∈ p, x.2.2 = none :=
  product_all (P := fun x => x.2.2 = none) (fun o ho y hy => by
    simp only [forksOf, List.mem_map, List.mem_filter] at ho
    obtain ⟨⟨c, ci⟩, -, rfl⟩ := ho
    simp only [List.mem_map] at hy
    obtain ⟨v, -, rfl⟩ := hy
    rfl) p hp

theorem options_guard {m : Nat} {cols : List Col} {r : Row} {read : Src → Option Val}
    {w : Write} {y : Val × Option Guard} (hy : y ∈ w.options m cols r read) :
    ∃ c ∈ w.choices, y.2 = c.guard := by
  simp only [Write.options, List.mem_flatMap] at hy
  obtain ⟨c, hc, hy⟩ := hy
  refine ⟨c, hc, ?_⟩
  split at hy
  · simp at hy
  · split at hy
    · split at hy
      · simp only [List.mem_singleton] at hy; rw [hy]
      · simp at hy
    · split at hy
      · split at hy
        · simp only [List.mem_map, List.mem_filter] at hy
          obtain ⟨v, -, rfl⟩ := hy
          rfl
        · simp at hy
      · simp only [List.mem_singleton] at hy; rw [hy]

/-- An update without copies: its successors are its row with one pick of its writes, where the
guard and the pick's guards hold on the row. -/
theorem mem_post_upd {a : Act} {m : Nat} {e : Ent} {holds : Row → Guard → Bool}
    {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hk : a.kind = .update) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) (n : Row) :
    n ∈ a.post m e holds pv os r ↔ ∃ p ∈ product (updOpts a m e r pv),
      holds r a.guard = true ∧ (p.all fun (_, _, g) => (g.map (holds r)).getD true) = true ∧
        n = { r with vals := p.foldl (fun vs (c, v, _) => vs.set c v) r.vals } := by
  have hfits : (a.writes.all fun w => w.choices.all (·.copy.isNone)) = true := by
    simp only [List.all_eq_true, Option.isNone_iff_eq_none]
    exact hcp
  unfold Act.post
  rw [hk]
  simp only [reduceCtorEq, ↓reduceIte, List.append_nil, List.mem_filterMap]
  constructor
  · rintro ⟨p, hp, hn⟩
    split at hn
    · rename_i hok
      cases hn
      simp only [Bool.and_eq_true] at hok
      exact ⟨p, hp, hok.1.2, hok.2, rfl⟩
    · cases hn
  · rintro ⟨p, hp, hg, hpg, rfl⟩
    refine ⟨p, hp, ?_⟩
    simp only [List.all_eq_true, Option.isNone_iff_eq_none] at hfits
    simp only [hg, hpg, List.all_eq_true, Bool.and_true, decide_true, ↓reduceIte,
      Option.some.injEq]
    rw [if_pos fun w hw => by
      have : (w.choices.all fun x => x.copy.isNone) = true := by
        simp only [List.all_eq_true, Option.isNone_iff_eq_none]
        exact hfits w hw
      simp [this]]

/-- A create without writes or a guard: its successors are its row present at base values, with
its owners, forked over the variation columns. -/
theorem mem_post_child {c : Act} {m : Nat} {e : Ent} {holds : Row → Guard → Bool}
    {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hk : c.kind = .create) (hw : c.writes = []) (hg : c.guard = [])
    (hh : ∀ x, holds x [] = true) (n : Row) :
    n ∈ c.post m e holds pv os r ↔ ∃ p ∈ product (forksOf e []),
      n = { ex := .present, vals := p.foldl (fun vs (c, v, _) => vs.set c v) e.baseVals,
            owners := os } := by
  unfold Act.post
  rw [hk]
  simp only [↓reduceIte, hw, hg, List.map_nil, List.nil_append, List.mem_filterMap, List.all_nil,
    List.foldl_nil, hh, Bool.and_true, Bool.true_and]
  constructor
  · rintro ⟨p, hp, hn⟩
    refine ⟨p, hp, ?_⟩
    have hpg : ∀ y : Row, (p.all fun x => (x.2.2.map (holds y)).getD true) = true := by
      intro y
      rw [List.all_eq_true]
      intro x hx
      rw [forks_none hp x hx]
      rfl
    simp only [hpg, ↓reduceIte, Option.some.injEq] at hn
    exact hn.symm
  · rintro ⟨p, hp, rfl⟩
    refine ⟨p, hp, ?_⟩
    have hpg : ∀ y : Row, (p.all fun x => (x.2.2.map (holds y)).getD true) = true := by
      intro y
      rw [List.all_eq_true]
      intro x hx
      rw [forks_none hp x hx]
      rfl
    simp [hpg]

/-- A created row with owners `os` and the values a pick of its forks gives. -/
def createdRow (e : Ent) (os : List (Option Nat)) (q : List (Nat × Val × Option Guard)) : Row :=
  { ex := .present, vals := q.foldl (fun vs (c, v, _) => vs.set c v) e.baseVals, owners := os }

/-- The two-entity step of `Core₃ₐ`: its row pairs are an update's row and a created child's,
forked apart. -/
theorem mem_post2 {a : Act} {o : Other} {m : Nat} {e eo : Ent}
    {holds2 : Row → Row → Guard → Bool} {holds1 : Row → Guard → Bool}
    {pv1 pv2 : Row → Nat → Nat → Option Val} {os oos : List (Option Nat)} {i j : Nat} {r ro : Row}
    {k : Nat} (hk : a.kind = .update) (hok : o.kind = .create) (how : o.writes = [])
    (hl : o.link = .parentOf k) (hh : ∀ x y, ∀ g ∈ Act.guards a, holds2 x y g = holds1 x g)
    (n1 n2 : Row) :
    (n1, n2) ∈ a.post2 o m e eo holds2 pv1 pv2 os oos i j r ro ↔
      (∃ p ∈ product (updOpts a m e r pv1), holds1 r a.guard = true ∧
        (p.all fun (_, _, g) => (g.map (holds1 r)).getD true) = true ∧
        n1 = { r with vals := p.foldl (fun vs (c, v, _) => vs.set c v) r.vals }) ∧
      ∃ q ∈ product (forksOf eo []), n2 = createdRow eo (oos.set k (some i)) q := by
  have ho1 : (writeOpts a.kind a.writes m e r (a.starts2 o e eo os oos i j r ro).1 pv1).map
      (fun (c, x) => ((true, c), x)) = tagOpts true (updOpts a m e r pv1) := by
    simp only [writeOpts, hk, Act.starts2, startRow, hl, reduceCtorEq, ↓reduceIte, List.append_nil]
    rfl
  have ho2 : (writeOpts o.kind o.writes m eo ro (a.starts2 o e eo os oos i j r ro).2 pv2).map
      (fun (c, x) => ((false, c), x)) = tagOpts false (forksOf eo []) := by
    simp only [writeOpts, hok, how, reduceCtorEq, ↓reduceIte, List.map_nil, List.nil_append]
    rfl
  have hstart : a.starts2 o e eo os oos i j r ro = (r, createdRow eo (oos.set k (some i)) []) := by
    simp [Act.starts2, startRow, hk, hok, hl, createdRow]
  have hrows : ∀ p q, a.rows2 o (a.starts2 o e eo os oos i j r ro)
      (tagPick true p ++ tagPick false q) =
      ({ r with vals := p.foldl (fun vs (c, v, _) => vs.set c v) r.vals },
        createdRow eo (oos.set k (some i)) q) := by
    intro p q
    rw [hstart]
    unfold Act.rows2
    dsimp only
    rw [if_neg (by rw [hk]; decide), if_neg (by rw [hok]; decide), List.foldl_append,
      List.foldl_append]
    rw [set_tagged true p, set_skip (side := false) (other := true) (by decide),
      set_skip (side := true) (other := false) (by decide), set_tagged false q]
    rfl
  have hguards : ∀ p ∈ product (updOpts a m e r pv1), ∀ q ∈ product (forksOf eo []), ∀ y,
      ((tagPick true p ++ tagPick false q).all fun x => (x.2.2.map (holds2 r y)).getD true) =
        (p.all fun x => (x.2.2.map (holds1 r)).getD true) := by
    intro p hp q hq y
    rw [List.all_append]
    have hq' : ((tagPick false q).all fun x => (x.2.2.map (holds2 r y)).getD true) = true := by
      simp only [tagPick, List.all_map, Function.comp_def, List.all_eq_true]
      intro x hx
      rw [forks_none hq x hx]
      rfl
    rw [hq', Bool.and_true]
    simp only [tagPick, List.all_map, Function.comp_def]
    apply all_congr_mem'
    intro x hx
    obtain ⟨ow, how', hm⟩ := mem_product_guard _ p hp x hx
    simp only [updOpts, List.mem_map] at how'
    obtain ⟨w, hw, rfl⟩ := how'
    obtain ⟨c, hc, hcg⟩ := mem_options_guard hm
    cases hg : x.2.2 with
    | none => rfl
    | some g =>
      have hgm : g ∈ Act.guards a := by
        simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap]
        exact Or.inr ⟨w, hw, c, hc, by rw [← hcg, hg]⟩
      simp only [Option.map_some, Option.getD_some, hh r y g hgm]
  unfold Act.post2
  simp only []
  rw [ho1, ho2, product2_append, product2_tag, product2_tag]
  simp only [hk, hok, reduceCtorEq, ↓reduceIte, List.mem_filterMap, List.mem_flatMap,
    List.mem_map]
  constructor
  · rintro ⟨pick, ⟨_, ⟨p, hp, rfl⟩, _, ⟨q, hq, rfl⟩, rfl⟩, hn⟩
    rw [hrows, hguards p hp q hq] at hn
    split at hn
    · rename_i hok'
      simp only [Option.some.injEq, Prod.mk.injEq] at hn
      obtain ⟨rfl, rfl⟩ := hn
      simp only [Bool.and_eq_true] at hok'
      rw [hh r _ a.guard (List.mem_cons_self ..)] at hok'
      exact ⟨⟨p, hp, hok'.1, hok'.2, rfl⟩, q, hq, rfl⟩
    · cases hn
  · rintro ⟨⟨p, hp, hg, hpg, rfl⟩, q, hq, rfl⟩
    refine ⟨_, ⟨_, ⟨p, hp, rfl⟩, _, ⟨q, hq, rfl⟩, rfl⟩, ?_⟩
    rw [hrows, hguards p hp q hq, hh r _ a.guard (List.mem_cons_self ..), hg, hpg]
    rfl

end RdraIsh.Deep
