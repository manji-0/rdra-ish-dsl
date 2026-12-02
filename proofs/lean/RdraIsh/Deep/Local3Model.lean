import RdraIsh.Deep.Local3Bind
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The model's two-entity step as two one-row steps

docs/design/lean-deep-compile.md, "Core₃". A two-entity step of `Core₃ₐ` (an update or create of
a row that creates a child naming it, `twoOk`) forks its two rows apart (`mem_post2`): the main
row's successors are those of its step alone (`mainAct`), the child's those of a create of it
(`childAct`) with the main row as its owner. The other shapes update or delete a row and update
a child naming it (`mem_post2U`, `mem_post2D`), or create a row and move an existing child to it
(`Local3Move.lean`).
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

/-- A create of a row without writes: its rows are those of `mem_post_child` where its guard holds
on the created row. -/
theorem mem_post_childG {c : Act} {m : Nat} {e : Ent} {holds : Row → Guard → Bool}
    {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hk : c.kind = .create) (hw : c.writes = []) (n : Row) :
    n ∈ c.post m e holds pv os r ↔ (∃ p ∈ product (forksOf e []),
      n = { ex := .present, vals := p.foldl (fun vs (c, v, _) => vs.set c v) e.baseVals,
            owners := os }) ∧ holds n c.guard = true := by
  unfold Act.post
  rw [hk]
  simp only [↓reduceIte, hw, List.map_nil, List.nil_append, List.mem_filterMap, List.all_nil,
    List.foldl_nil, Bool.true_and]
  have hpg : ∀ p ∈ product (forksOf e []), ∀ y : Row,
      (p.all fun x => (x.2.2.map (holds y)).getD true) = true := by
    intro p hp y
    rw [List.all_eq_true]
    intro x hx
    rw [forks_none hp x hx]
    rfl
  constructor
  · rintro ⟨p, hp, hn⟩
    simp only [hpg p hp, Bool.and_true] at hn
    split at hn
    · rename_i hok
      cases hn
      exact ⟨⟨p, hp, rfl⟩, hok⟩
    · cases hn
  · rintro ⟨⟨p, hp, rfl⟩, hg⟩
    refine ⟨p, hp, ?_⟩
    simp [hpg p hp, hg]

/-- Row `start` with the values a pick gives its columns. -/
def pickRow (start : Row) (p : List (Nat × Val × Option Guard)) : Row :=
  { start with vals := p.foldl (fun vs (c, v, _) => vs.set c v) start.vals }

/-- The row a guard of a step of kind `kind` reads: the successor of a created row, else the row
before the step. -/
def readRow (kind : Kind) (n r : Row) : Row := if kind = .create then n else r

theorem all_or_left {α : Type} {l : List α} {f g : α → Bool} (h : ∀ x ∈ l, f x = true) :
    (l.all fun x => f x || g x) = true :=
  List.all_eq_true.mpr fun x hx => by rw [h x hx]; rfl

theorem foldl_fix {α β : Type} {f : α → β → α} {ws : List β} (h : ∀ w ∈ ws, ∀ vs, f vs w = vs)
    (vs : α) : ws.foldl f vs = vs := by
  induction ws generalizing vs with
  | nil => rfl
  | cons w ws ih =>
    rw [List.foldl_cons, h w (List.mem_cons_self ..)]
    exact ih (fun w' hw' => h w' (List.mem_cons_of_mem _ hw')) vs

theorem ownCopy_none {w : Write} (h : ∀ c ∈ w.choices, c.copy = none) : w.ownCopy = none := by
  unfold Write.ownCopy
  split
  · rename_i c hc
    rw [h c (by simp [hc])]
  · rfl

/-- A step of one row without copies, not a delete: its successors are its start with one pick of
its writes, where the guard and the pick's guards hold on the row the guard reads. -/
theorem mem_post_nc {a : Act} {m : Nat} {e : Ent} {holds : Row → Guard → Bool}
    {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r : Row}
    (hk : a.kind ≠ .delete) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) (n : Row) :
    n ∈ a.post m e holds pv os r ↔
      ∃ p ∈ product (writeOpts a.kind a.writes m e r (startRow a.kind e os r) pv),
        holds (readRow a.kind (pickRow (startRow a.kind e os r) p) r) a.guard = true ∧
        (p.all fun (_, _, g) =>
          (g.map (holds (readRow a.kind (pickRow (startRow a.kind e os r) p) r))).getD true) =
          true ∧
        n = pickRow (startRow a.kind e os r) p := by
  have hfits : (a.writes.all fun w => w.choices.all (·.copy.isNone)) = true := by
    simp only [List.all_eq_true, Option.isNone_iff_eq_none]
    exact hcp
  have hfits' : ∀ w ∈ a.writes, (w.choices.all fun x => x.copy.isNone) = true := by
    intro w hw
    simp only [List.all_eq_true, Option.isNone_iff_eq_none]
    exact hcp w hw
  unfold Act.post
  cases hka : a.kind with
  | delete => exact absurd hka hk
  | update =>
    simp only [reduceCtorEq, ↓reduceIte, List.append_nil, List.mem_filterMap, writeOpts,
      startRow, readRow, pickRow]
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
      simp only [hg, hpg, Bool.and_true, all_or_left hfits', Bool.true_and, ↓reduceIte]
  | create =>
    simp only [↓reduceIte, List.mem_filterMap, writeOpts, startRow, readRow, pickRow, reduceCtorEq]
    constructor
    · rintro ⟨p, hp, hn⟩
      rw [foldl_fix (ws := a.writes) (fun w hw vs => by
        have := ownCopy_none (hcp w hw); split <;> simp_all)] at hn
      split at hn
      · rename_i hok
        cases hn
        simp only [Bool.and_eq_true] at hok
        exact ⟨p, hp, hok.1.2, hok.2, rfl⟩
      · cases hn
    · rintro ⟨p, hp, hg, hpg, rfl⟩
      refine ⟨p, hp, ?_⟩
      rw [foldl_fix (ws := a.writes) (fun w hw vs => by
        have := ownCopy_none (hcp w hw); split <;> simp_all)]
      simp only [hg, hpg, Bool.and_true, all_or_left hfits', Bool.true_and, ↓reduceIte]

/-- A created row with owners `os` and the values a pick of its forks gives. -/
def createdRow (e : Ent) (os : List (Option Nat)) (q : List (Nat × Val × Option Guard)) : Row :=
  { ex := .present, vals := q.foldl (fun vs (c, v, _) => vs.set c v) e.baseVals, owners := os }

theorem writeOpts_guard {kind : Kind} {ws : List Write} {m : Nat} {e : Ent} {r start : Row}
    {pv : Row → Nat → Nat → Option Val} {p : List (Nat × Val × Option Guard)}
    (hp : p ∈ product (writeOpts kind ws m e r start pv)) :
    ∀ x ∈ p, ∀ g, x.2.2 = some g → ∃ w ∈ ws, ∃ c ∈ w.choices, c.guard = some g := by
  intro x hx g hg
  obtain ⟨op, hop, hm⟩ := mem_product_guard _ p hp x hx
  unfold writeOpts at hop
  split at hop
  · simp at hop
  · simp only [List.mem_append, List.mem_map] at hop
    rcases hop with ⟨w, hw, rfl⟩ | hf
    · obtain ⟨c, hc, hcg⟩ := options_guard hm
      exact ⟨w, hw, c, hc, by rw [← hcg, ← hg]⟩
    · split at hf
      · simp only [List.mem_map, List.mem_filter] at hf
        obtain ⟨⟨c, ci⟩, -, rfl⟩ := hf
        simp only [List.mem_map] at hm
        obtain ⟨v, -, hv⟩ := hm
        simp only [Prod.mk.injEq] at hv
        rw [← hv.2] at hg
        cases hg
      · simp at hf

/-- The two-entity step of `Core₃ₐ`: its row pairs are a step of its main row alone and a
created child's row, forked apart. -/
theorem mem_post2 {a : Act} {o : Other} {m : Nat} {e eo : Ent}
    {holds2 : Row → Row → Guard → Bool} {holds1 : Row → Guard → Bool}
    {pv1 pv2 : Row → Nat → Nat → Option Val} {os oos : List (Option Nat)} {i j : Nat} {r ro : Row}
    {k : Nat} (hk : a.kind ≠ .delete) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none)
    (hok : o.kind = .create) (how : o.writes = [])
    (hl : o.link = .parentOf k) (hh : ∀ x y, ∀ g ∈ Act.guards a, holds2 x y g = holds1 x g)
    (n1 n2 : Row) :
    (n1, n2) ∈ a.post2 o m e eo holds2 pv1 pv2 os oos i j r ro ↔
      n1 ∈ a.post m e holds1 pv1 os r ∧
      ∃ q ∈ product (forksOf eo []), n2 = createdRow eo (oos.set k (some i)) q := by
  rw [mem_post_nc hk hcp]
  have hstart : a.starts2 o e eo os oos i j r ro =
      (startRow a.kind e os r, createdRow eo (oos.set k (some i)) []) := by
    unfold Act.starts2
    simp only [hl, hok, Bool.or_true, decide_true, ↓reduceIte, startRow, createdRow,
      List.foldl_nil]
  have ho1 : (writeOpts a.kind a.writes m e r (a.starts2 o e eo os oos i j r ro).1 pv1).map
      (fun (c, x) => ((true, c), x)) =
        tagOpts true (writeOpts a.kind a.writes m e r (startRow a.kind e os r) pv1) := by
    rw [hstart]; rfl
  have ho2 : (writeOpts o.kind o.writes m eo ro (a.starts2 o e eo os oos i j r ro).2 pv2).map
      (fun (c, x) => ((false, c), x)) = tagOpts false (forksOf eo []) := by
    simp only [writeOpts, hok, how, reduceCtorEq, ↓reduceIte, List.map_nil, List.nil_append]
    rfl
  have hrows : ∀ p q, a.rows2 o (a.starts2 o e eo os oos i j r ro)
      (tagPick true p ++ tagPick false q) =
      (pickRow (startRow a.kind e os r) p, createdRow eo (oos.set k (some i)) q) := by
    intro p q
    rw [hstart]
    unfold Act.rows2
    dsimp only
    rw [if_neg hk, if_neg (by rw [hok]; decide), List.foldl_append,
      List.foldl_append]
    rw [set_tagged true p, set_skip (side := false) (other := true) (by decide),
      set_skip (side := true) (other := false) (by decide), set_tagged false q]
    rfl
  have hguards : ∀ p ∈ product (writeOpts a.kind a.writes m e r (startRow a.kind e os r) pv1),
      ∀ q ∈ product (forksOf eo []), ∀ x y,
      ((tagPick true p ++ tagPick false q).all fun z => (z.2.2.map (holds2 x y)).getD true) =
        (p.all fun z => (z.2.2.map (holds1 x)).getD true) := by
    intro p hp q hq x y
    rw [List.all_append]
    have hq' : ((tagPick false q).all fun z => (z.2.2.map (holds2 x y)).getD true) = true := by
      simp only [tagPick, List.all_map, Function.comp_def, List.all_eq_true]
      intro z hz
      rw [forks_none hq z hz]
      rfl
    rw [hq', Bool.and_true]
    simp only [tagPick, List.all_map, Function.comp_def]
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
    obtain ⟨⟨hg, hpg⟩, rfl, rfl⟩ := hn
    exact ⟨⟨p, hp, by simpa [readRow] using hg, by simpa [readRow] using hpg, rfl⟩, q, hq, rfl⟩
  · rintro ⟨⟨p, hp, hg, hpg, rfl⟩, q, hq, rfl⟩
    refine ⟨_, ⟨_, ⟨p, hp, rfl⟩, _, ⟨q, hq, rfl⟩, rfl⟩, ?_⟩
    rw [hrows, hguards p hp q hq, hga]
    simp only [readRow] at hg hpg
    simp [Option.ite_none_right_eq_some, hg, hpg]

/-- The two-entity step of `Core₃ₐ` that updates a row and a child: its row pairs are a step of
its main row alone and an update of the child's, forked apart. -/
theorem mem_post2U {a : Act} {o : Other} {m : Nat} {e eo : Ent}
    {holds2 : Row → Row → Guard → Bool} {holds1 holdsC : Row → Guard → Bool}
    {pv1 pv2 : Row → Nat → Nat → Option Val} {os oos : List (Option Nat)} {i j : Nat} {r ro : Row}
    {k : Nat} (hk : a.kind = .update) (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none)
    (hou : o.kind = .update)
    (hh2 : ∀ x y, ∀ w ∈ o.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g → holds2 x y g = holdsC y g)
    (hl : o.link = .parentOf k) (hh : ∀ x y, ∀ g ∈ Act.guards a, holds2 x y g = holds1 x g)
    (n1 n2 : Row) :
    (n1, n2) ∈ a.post2 o m e eo holds2 pv1 pv2 os oos i j r ro ↔
      n1 ∈ a.post m e holds1 pv1 os r ∧
      ∃ q ∈ product (writeOpts .update o.writes m eo ro ro pv2),
        (q.all fun z => (z.2.2.map (holdsC ro)).getD true) = true ∧ n2 = pickRow ro q := by
  have hkd : a.kind ≠ .delete := by rw [hk]; decide
  rw [mem_post_nc hkd hcp]
  have hstart : a.starts2 o e eo os oos i j r ro = (startRow a.kind e os r, ro) := by
    unfold Act.starts2
    simp only [hl, hk, hou, startRow, reduceCtorEq, decide_false, Bool.or_self,
      Bool.false_eq_true, ↓reduceIte]
  have ho1 : (writeOpts a.kind a.writes m e r (a.starts2 o e eo os oos i j r ro).1 pv1).map
      (fun (c, x) => ((true, c), x)) =
        tagOpts true (writeOpts a.kind a.writes m e r (startRow a.kind e os r) pv1) := by
    rw [hstart]; rfl
  have ho2 : (writeOpts o.kind o.writes m eo ro (a.starts2 o e eo os oos i j r ro).2 pv2).map
      (fun (c, x) => ((false, c), x)) = tagOpts false (writeOpts .update o.writes m eo ro ro pv2) := by
    rw [hstart, hou]; rfl
  have hrows : ∀ p q, a.rows2 o (a.starts2 o e eo os oos i j r ro)
      (tagPick true p ++ tagPick false q) = (pickRow (startRow a.kind e os r) p, pickRow ro q) := by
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

theorem options_read {m : Nat} {cols : List Col} {r : Row} {read read' : Src → Option Val}
    {w : Write} (h : ∀ c ∈ w.choices, c.copy = none) :
    w.options m cols r read = w.options m cols r read' := by
  unfold Write.options
  apply flatMap_congr_mem
  intro c hc
  simp only [h c hc]

theorem writeOpts_read {kind : Kind} {ws : List Write} {m : Nat} {e : Ent} {r start start' : Row}
    {pv pv' : Row → Nat → Nat → Option Val} (h : ∀ w ∈ ws, ∀ c ∈ w.choices, c.copy = none) :
    writeOpts kind ws m e r start pv = writeOpts kind ws m e r start' pv' := by
  unfold writeOpts
  split
  · rfl
  · dsimp only
    congr 1
    apply List.map_congr_left
    intro w hw
    rw [options_read (h w hw)]

/-! ## The split model -/

theorem created_M3 (M : Model) : (M3 M).created = M.created := by
  funext i
  simp only [Model.created, Model.allActs, M3, List.any_append, List.any_flatMap]
  congr 1
  apply congrArg
  funext a
  unfold splitAct
  cases ho : a.other with
  | none => simp
  | some o => simp [Act.writesAs, mainAct, childAct, ho]

theorem starts_M3 (M : Model) : (M3 M).starts = M.starts := by
  funext β e i k
  simp only [Model.starts, created_M3]

theorem inits_M3 (M : Model) (β : Bounds) : (M3 M).inits β = M.inits β := by
  simp only [Model.inits, Model.startVals, starts_M3, created_M3]
  rfl

theorem mainAct_mem {M : Model} {a : Act} {o : Other} (ha : a ∈ M.acts) (hao : a.other = some o) :
    mainAct a ∈ (M3 M).acts :=
  List.mem_flatMap.mpr ⟨a, ha, by simp [splitAct, hao]⟩

theorem childAct_mem {M : Model} {a : Act} {o : Other} (ha : a ∈ M.acts)
    (hao : a.other = some o) : childAct a o ∈ (M3 M).acts :=
  List.mem_flatMap.mpr ⟨a, ha, by simp [splitAct, hao]⟩

theorem oneAct_mem {M : Model} {a : Act} (ha : a ∈ M.acts) (hao : a.other = none) :
    a ∈ (M3 M).acts :=
  List.mem_flatMap.mpr ⟨a, ha, by simp [splitAct, hao]⟩

/-- No guard of a `Core₂ₐ` action, its own or a write's, reads a write's path (`At.along`). -/
theorem Core2a.noAlong {M : Model} (hc : Core2a M) {a : Act} (ha : a ∈ M.acts) :
    ∀ g ∈ Act.guards a, ∀ rd ∈ g, ∀ j, rd.place ≠ .along j := by
  intro g hg rd hrd j hj
  simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap] at hg
  rcases hg with rfl | ⟨w, hw, c, hc', hcg⟩
  · rcases hc.places a ha rd hrd with hp | hp | hp | hp <;>
      simp [hj, isParentPlace, isChildPlace, isFreePlace] at hp
  · have hp := (hc.choiceGuards a ha w hw c hc' g hcg rd hrd).1
    rw [hj] at hp
    cases hp

/-- A guard without reads of the other row, and without a write's path, which may read it,
holds whatever that row is. -/
theorem guardHolds_noOther (M : Model) (s : State) (ent i : Nat) (other : Option (Nat × Row))
    (now : Row) {g : Guard} (h : ∀ rd ∈ g, rd.place ≠ .other)
    (ha : ∀ rd ∈ g, ∀ j, rd.place ≠ .along j) :
    M.guardHolds s ent i other now g = M.guardHolds s ent i none now g := by
  unfold Model.guardHolds
  apply all_congr_mem'
  intro rd hrd
  have hp := h rd hrd
  unfold Model.readHolds
  cases hpl : rd.place with
  | other => exact absurd hpl hp
  | along j => exact absurd hpl (ha rd hrd j)
  | _ => rfl

theorem fill_optional : ∀ (keys : List Key) (ps : List Nat), (∀ kk ∈ keys, kk.optional = true) →
    fillOwners keys ps = keys.map Key.base
  | [], _, _ => rfl
  | kk :: ks, ps, h => by
    have h0 := h kk (List.mem_cons_self ..)
    simp only [fillOwners, h0, ↓reduceIte, List.map_cons, Key.base,
      fill_optional ks ps fun x hx => h x (List.mem_cons_of_mem _ hx)]

/-- The owners of a created child whose only mandatory key `k` takes slot `i`. -/
theorem fill_set : ∀ (keys : List Key) (k i : Nat) {key : Key}, keys[k]? = some key →
    key.optional = false → (∀ ki kk, keys[ki]? = some kk → ki ≠ k → kk.optional = true) →
    fillOwners keys [i] = (keys.map Key.base).set k (some i)
  | [], _, _, _, hk, _, _ => by simp at hk
  | kk :: ks, 0, i, key, hk, hko, hopt => by
    simp only [List.getElem?_cons_zero, Option.some.injEq] at hk
    subst hk
    simp only [fillOwners, hko, Bool.false_eq_true, ↓reduceIte, List.map_cons, List.set_cons_zero]
    rw [fill_optional ks [] fun x hx => by
      obtain ⟨n, hn⟩ := List.mem_iff_getElem?.mp hx
      exact hopt (n + 1) x (by simpa using hn) (by omega)]
  | kk :: ks, k + 1, i, key, hk, hko, hopt => by
    have h0 : kk.optional = true := hopt 0 kk rfl (by omega)
    simp only [fillOwners, h0, ↓reduceIte, List.map_cons, List.set_cons_succ, Key.base]
    rw [fill_set ks k i (by simpa using hk) hko fun ki x hx hne =>
      hopt (ki + 1) x (by simpa using hx) (by omega)]

/-- A two-entity step copies nothing, on either row. -/
def TwoCopies (a : Act) (o : Other) : Prop :=
  ∀ w ∈ a.writes ++ o.writes, ∀ c ∈ w.choices, c.copy = none

theorem two_copies {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) : TwoCopies a o := by
  simp only [twoOk, hao, Bool.and_eq_true, List.all_eq_true, Option.isNone_iff_eq_none] at h
  exact h.1.2

theorem TwoCopies.main {a : Act} {o : Other} (h : TwoCopies a o) :
    ∀ w ∈ (mainAct a).writes, ∀ c ∈ w.choices, c.copy = none :=
  fun w hw c hc => h w (List.mem_append_left _ hw) c hc

theorem TwoCopies.child {a : Act} {o : Other} (h : TwoCopies a o) :
    ∀ w ∈ (childAct a o).writes, ∀ c ∈ w.choices, c.copy = none := by
  intro w hw c hc
  simp only [childAct, childWrites, List.mem_map] at hw
  obtain ⟨w', hw', rfl⟩ := hw
  simp only [List.mem_map] at hc
  obtain ⟨c', hc', rfl⟩ := hc
  exact h w' (List.mem_append_right _ hw') c' hc'

/-- The facts `twoOk` gives of a two-entity step. -/
structure TwoAct (M : Model) (a : Act) (o : Other) (k : Nat) (eo : Ent) : Prop where
  other : a.other = some o
  kind : a.kind = .update ∨ a.kind = .create
  keys : a.kind = .create → ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys, kk.optional = true
  okind : o.kind = .create
  owrites : o.writes = []
  otherQ : ∀ rd ∈ a.guard, rd.place = .other → rd.quants = []
  link : o.link = .parentOf k
  oent : M.ents[o.ent]? = some eo
  key : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent ∧ key.optional = false
  opt : ∀ ki kk, eo.keys[ki]? = some kk → ki ≠ k → kk.optional = true
  copies : TwoCopies a o

/-- What `twoOk` gives of a two-entity step: its link, and the facts of one of its shapes. -/
theorem twoOk_spec {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) :
    (∀ rd ∈ a.guard, rd.place = .other → rd.quants = []) ∧ ∃ k ce key, o.link = .parentOf k ∧
      M.ents[o.ent]? = some ce ∧ ce.keys[k]? = some key ∧ key.parent = a.ent ∧
      (((a.kind = .update ∨ (a.kind = .create ∧
            (M.ents[a.ent]?.all fun e => e.keys.all (·.optional)) = true)) ∧
          o.kind = .create ∧ o.writes = [] ∧ key.optional = false ∧
          ∀ ki kk, ce.keys[ki]? = some kk → ki ≠ k → kk.optional = true) ∨
        (((a.kind = .update ∨ a.kind = .delete) ∨ (a.kind = .create ∧
            (M.ents[a.ent]?.all fun e => e.keys.all (·.optional)) = true)) ∧ o.kind = .update ∧
          ∀ w ∈ o.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g → ∀ rd ∈ g, rd.place = .other ∧ rd.quants = []) ∨
        ((a.kind = .update ∨ (a.kind = .create ∧
            (M.ents[a.ent]?.all fun e => e.keys.all (·.optional)) = true)) ∧
          o.kind = .create ∧ o.writes = [] ∧ key.optional = true ∧
          ∀ kk ∈ ce.keys, kk.optional = true)) := by
  simp only [twoOk, hao, Bool.and_eq_true, List.all_eq_true, bne_iff_ne, ne_eq] at h
  obtain ⟨⟨hno, -⟩, hl⟩ := h
  refine ⟨fun rd hrd hp => ?_, ?_⟩
  · have := hno rd hrd
    simpa [hp] using this
  split at hl
  · rename_i k ce hlk hce
    split at hl
    · rename_i key hkey
      simp only [Bool.and_eq_true, beq_iff_eq, Bool.or_eq_true, Bool.not_eq_true',
        List.all_eq_true, List.isEmpty_iff, Option.isNone_iff_eq_none] at hl
      obtain ⟨hkp, hl⟩ := hl
      refine ⟨k, ce, key, hlk, hce, hkey, hkp, ?_⟩
      rcases hl with (⟨⟨⟨⟨hk, hok⟩, how⟩, hko⟩, hall⟩ | ⟨⟨hu, hou⟩, hg⟩) | hO
      · refine Or.inl ⟨hk, hok, how, hko, fun ki kk hkk hne => ?_⟩
        rcases hall (kk, ki) (List.mem_zipIdx_iff_getElem?.mpr hkk) with h | h
        · exact absurd (by simpa using h) hne
        · exact h
      · refine Or.inr (Or.inl ⟨hu, hou, fun w hw c hc g hcg rd hrd => ?_⟩)
        have := hg w hw c hc
        rw [hcg] at this
        simp only [Option.all_some, List.all_eq_true, Bool.and_eq_true, beq_iff_eq,
          List.isEmpty_iff] at this
        exact this rd hrd
      · exact Or.inr (Or.inr (by simpa [and_assoc] using hO))
    · cases hl
  · cases hl

theorem TwoAct.of {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) (hok : o.kind = .create) (hmv : moves M a = false) :
    ∃ k eo, TwoAct M a o k eo := by
  obtain ⟨hno, k, ce, key, hlk, hce, hkey, hkp, hc | ⟨-, hou, -⟩ | ⟨-, -, -, hko, -⟩⟩ :=
    twoOk_spec hao h
  · obtain ⟨hk0, hok, how, hko, hopt⟩ := hc
    have hk : a.kind = .update ∨ a.kind = .create := hk0.imp id (·.1)
    have hkeys : a.kind = .create → ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys,
        kk.optional = true := by
      intro hc e he kk hkk
      rcases hk0 with hu | ⟨-, hall⟩
      · rw [hu] at hc; cases hc
      · rw [he] at hall
        simp only [Option.all_some, List.all_eq_true] at hall
        exact hall kk hkk
    exact ⟨k, ce, hao, hk, hkeys, hok, how, hno, hlk, hce, ⟨key, hkey, hkp, hko⟩, hopt, two_copies hao h⟩
  · rw [hok] at hou; cases hou
  · simp [moves, hao, hok, hlk, Model.keyOptional, hce, hkey, hko] at hmv

/-- The facts `twoOk` gives of a two-entity step that creates a child on an `.optional()` key. -/
structure TwoActO (M : Model) (a : Act) (o : Other) (k : Nat) (eo : Ent) : Prop where
  other : a.other = some o
  kind : a.kind = .update ∨ a.kind = .create
  keys : a.kind = .create → ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys, kk.optional = true
  okind : o.kind = .create
  owrites : o.writes = []
  otherQ : ∀ rd ∈ a.guard, rd.place = .other → rd.quants = []
  link : o.link = .parentOf k
  oent : M.ents[o.ent]? = some eo
  key : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent ∧ key.optional = true
  opt : ∀ kk ∈ eo.keys, kk.optional = true
  copies : TwoCopies a o

theorem TwoActO.of {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) (hok : o.kind = .create) (hmv : moves M a = true) :
    ∃ k eo, TwoActO M a o k eo := by
  obtain ⟨hno, k, ce, key, hlk, hce, hkey, hkp, ⟨-, -, -, hko, -⟩ | ⟨-, hou, -⟩ | hc⟩ :=
    twoOk_spec hao h
  · simp [moves, hao, hok, hlk, Model.keyOptional, hce, hkey, hko] at hmv
  · rw [hok] at hou; cases hou
  · obtain ⟨hk0, -, how, hko, hopt⟩ := hc
    have hk : a.kind = .update ∨ a.kind = .create := hk0.imp id (·.1)
    have hkeys : a.kind = .create → ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys,
        kk.optional = true := by
      intro hc e he kk hkk
      rcases hk0 with hu | ⟨-, hall⟩
      · rw [hu] at hc; cases hc
      · rw [he] at hall
        simp only [Option.all_some, List.all_eq_true] at hall
        exact hall kk hkk
    exact ⟨k, ce, hao, hk, hkeys, hok, how, hno, hlk, hce, ⟨key, hkey, hkp, hko⟩, hopt, two_copies hao h⟩

/-- The facts `twoOk` gives of a two-entity step that updates a row and one child naming it. -/
structure TwoActU (M : Model) (a : Act) (o : Other) (k : Nat) (eo : Ent) : Prop where
  other : a.other = some o
  kind : a.kind = .update
  okind : o.kind = .update
  guards : ∀ w ∈ o.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g → ∀ rd ∈ g, rd.place = .other ∧ rd.quants = []
  otherQ : ∀ rd ∈ a.guard, rd.place = .other → rd.quants = []
  link : o.link = .parentOf k
  oent : M.ents[o.ent]? = some eo
  key : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent
  copies : TwoCopies a o

theorem TwoActU.of {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) (hou : o.kind = .update) (hu : a.kind = .update) :
    ∃ k eo, TwoActU M a o k eo := by
  obtain ⟨hno, k, ce, key, hlk, hce, hkey, hkp, ⟨-, hok, -⟩ | ⟨-, -, hg⟩ | ⟨-, hok', -⟩⟩ := twoOk_spec hao h
  all_goals try (first | (rw [hou] at hok; cases hok) | (rw [hou] at hok'; cases hok'))
  · exact ⟨k, ce, hao, hu, hou, hg, hno, hlk, hce, ⟨key, hkey, hkp⟩, two_copies hao h⟩

/-- The facts `twoOk` gives of a two-entity step that deletes a row and updates a child. -/
structure TwoActD (M : Model) (a : Act) (o : Other) (k : Nat) (eo : Ent) : Prop where
  other : a.other = some o
  kind : a.kind = .delete
  okind : o.kind = .update
  guards : ∀ w ∈ o.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g → ∀ rd ∈ g, rd.place = .other ∧ rd.quants = []
  otherQ : ∀ rd ∈ a.guard, rd.place = .other → rd.quants = []
  link : o.link = .parentOf k
  oent : M.ents[o.ent]? = some eo
  key : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent
  copies : TwoCopies a o

theorem TwoActD.of {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) (hou : o.kind = .update) (hd : a.kind = .delete) :
    ∃ k eo, TwoActD M a o k eo := by
  obtain ⟨hno, k, ce, key, hlk, hce, hkey, hkp, ⟨-, hok, -⟩ | ⟨-, -, hg⟩ | ⟨-, hok', -⟩⟩ := twoOk_spec hao h
  all_goals try (first | (rw [hou] at hok; cases hok) | (rw [hou] at hok'; cases hok'))
  · exact ⟨k, ce, hao, hd, hou, hg, hno, hlk, hce, ⟨key, hkey, hkp⟩, two_copies hao h⟩

/-- The facts `twoOk` gives of a two-entity step that creates a row and moves an existing child to
it. -/
structure TwoActR (M : Model) (a : Act) (o : Other) (k : Nat) (eo : Ent) : Prop where
  other : a.other = some o
  kind : a.kind = .create
  keys : ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys, kk.optional = true
  okind : o.kind = .update
  guards : ∀ w ∈ o.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g → ∀ rd ∈ g, rd.place = .other ∧ rd.quants = []
  otherQ : ∀ rd ∈ a.guard, rd.place = .other → rd.quants = []
  link : o.link = .parentOf k
  oent : M.ents[o.ent]? = some eo
  key : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent
  copies : TwoCopies a o

theorem TwoActR.of {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) (hou : o.kind = .update) (hc : a.kind = .create) :
    ∃ k eo, TwoActR M a o k eo := by
  obtain ⟨hno, k, ce, key, hlk, hce, hkey, hkp, ⟨-, hok, -⟩ | ⟨hk, -, hg⟩ | ⟨-, hok', -⟩⟩ := twoOk_spec hao h
  all_goals try (first | (rw [hou] at hok; cases hok) | (rw [hou] at hok'; cases hok'))
  · have hkeys : ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys, kk.optional = true := by
      intro e he kk hkk
      rcases hk with hk | ⟨-, hall⟩
      · rcases hk with hk | hk <;> rw [hk] at hc <;> cases hc
      · rw [he] at hall
        simp only [Option.all_some, List.all_eq_true] at hall
        exact hall kk hkk
    exact ⟨k, ce, hao, hc, hkeys, hou, hg, hno, hlk, hce, ⟨key, hkey, hkp⟩, two_copies hao h⟩

/-- The main row of a two-entity step that updates a child is updated, deleted or created. -/
theorem twoU_kind {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) (hou : o.kind = .update) :
    a.kind = .update ∨ a.kind = .delete ∨ a.kind = .create := by
  obtain ⟨-, -, -, -, -, -, -, -, ⟨-, hok, -⟩ | ⟨hk, -, -⟩ | ⟨-, hok', -⟩⟩ := twoOk_spec hao h
  all_goals try (first | (rw [hou] at hok; cases hok) | (rw [hou] at hok'; cases hok'))
  · rcases hk with (hk | hk) | ⟨hk, -⟩
    · exact Or.inl hk
    · exact Or.inr (Or.inl hk)
    · exact Or.inr (Or.inr hk)

theorem TwoAct.kind_ne {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h : TwoAct M a o k eo) : a.kind ≠ .delete := by
  rcases h.kind with h' | h' <;> rw [h'] <;> decide

theorem skip_owners {eo : Ent} {s : State} {k : Nat}
    (hopt : ∀ ki kk, eo.keys[ki]? = some kk → ki ≠ k → kk.optional = true) :
    ownerChoicesSkip .create eo s (some k) = [eo.baseOwners] := by
  unfold ownerChoicesSkip
  simp only [↓reduceIte]
  rw [show eo.baseOwners = (eo.keys.zipIdx.map fun (x : Key × Nat) => x.1.base) by
    rw [show (eo.keys.zipIdx.map fun (x : Key × Nat) => x.1.base) =
        (eo.keys.zipIdx.map Prod.fst).map Key.base by rw [List.map_map]; rfl,
      List.zipIdx_map_fst]
    rfl]
  apply cartesian_single
  rintro ⟨kk, ki⟩ hm
  have hkk := List.mem_zipIdx_iff_getElem?.mp hm
  by_cases hki : ki = k
  · subst hki; simp
  · simp [hopt ki kk hkk hki]

theorem rowHolds_nil (x : Row) : rowHolds x [] = true := rfl

/-- A create of the parent reads no parent of its own: its keys are `.optional()`. -/
theorem readsParent_main {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoAct M a o k eo) (hcr : a.kind = .create)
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
    rw [h.copies.main w hw c hc] at hc'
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
theorem main_owners {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoAct M a o k eo) {e : Ent}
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
    simp [hopt kk hkk, readsParent_main h3 ha h hcr he ki]

theorem ownersOf_main {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h : TwoAct M a o k eo) {e : Ent} (he : M.ents[a.ent]? = some e) :
    ownersOf (mainAct a) e [] = e.baseOwners := by
  rcases h.kind with hu | hcr
  · simp [ownersOf, mainAct, hu]
  · simp only [ownersOf, mainAct, hcr, ↓reduceIte]
    exact fill_optional e.keys [] (h.keys hcr e he)

theorem guardHolds_other_row (M : Model) (s : State) (ent i j : Nat) (x y : Row) {g : Guard}
    (h : ∀ rd ∈ g, rd.place = .other ∧ rd.quants = []) :
    M.guardHolds s ent i (some (j, y)) x g = rowHolds y g := by
  unfold Model.guardHolds rowHolds
  apply all_congr_mem'
  intro rd hrd
  obtain ⟨hp, hq⟩ := h rd hrd
  unfold Model.readHolds
  simp [hp, hq]

/-- The reads of a two-entity step's guard of the other row. -/
abbrev otherReads (a : Act) : Guard := a.guard.filter (·.place == .other)

/-- A two-entity step's guard holds iff its parent's part's does and its reads of the other row
hold on that row. -/
theorem guardHolds_split (M : Model) (s : State) (ent i j : Nat) (x y : Row) {a : Act}
    (h : ∀ rd ∈ a.guard, rd.place = .other → rd.quants = []) :
    M.guardHolds s ent i (some (j, y)) x a.guard =
      (M.guardHolds s ent i (some (j, y)) x (mainAct a).guard && rowHolds y (otherReads a)) := by
  rw [← guardHolds_other_row M s ent i j x y (g := otherReads a) fun rd hrd => by
    have hm := List.mem_filter.mp hrd
    have hp : rd.place = .other := by simpa using hm.2
    exact ⟨hp, h rd hm.1 hp⟩]
  unfold Model.guardHolds
  rw [all_partition (fun rd => rd.place != .other)]
  congr 2
  apply List.filter_congr
  intro rd _
  simp only [bne, Bool.not_not]

/-- The child's part's guard is the step's reads of the other row. -/
theorem rowHolds_childAct (a : Act) (o : Other) (x : Row) :
    rowHolds x (paramAct (childAct a o)).guard = rowHolds x (otherReads a) := by
  simp [rowHolds, paramAct, childAct, otherToParam, otherReads, List.filter_map,
    Function.comp_def]

/-- A two-entity step whose guard is its parent's part's and `holdsO` of the other row: its row
pairs are those of the step with its parent's part's guard where `holdsO` holds on the other row,
read on its post-state when created and its pre-state otherwise. -/
theorem mem_post2_other {a : Act} {o : Other} {m : Nat} {e eo : Ent}
    {holds2 : Row → Row → Guard → Bool} {holdsO : Row → Bool}
    {pv1 pv2 : Row → Nat → Nat → Option Val} {os oos : List (Option Nat)} {i j : Nat} {r ro : Row}
    (hh : ∀ x y, holds2 x y a.guard = (holds2 x y (mainAct a).guard && holdsO y))
    (n1 n2 : Row) :
    (n1, n2) ∈ a.post2 o m e eo holds2 pv1 pv2 os oos i j r ro ↔
      (n1, n2) ∈ (mainAct a).post2 o m e eo holds2 pv1 pv2 os oos i j r ro ∧
        holdsO (readRow o.kind n2 ro) = true := by
  unfold Act.post2
  rw [show (mainAct a).starts2 o e eo os oos i j r ro = a.starts2 o e eo os oos i j r ro from rfl]
  generalize a.starts2 o e eo os oos i j r ro = st
  simp only [show (mainAct a).kind = a.kind from rfl, show (mainAct a).writes = a.writes from rfl,
    show ∀ p, (mainAct a).rows2 o st p = a.rows2 o st p from fun _ => rfl,
    List.mem_filterMap, hh, Option.ite_none_right_eq_some, Bool.and_eq_true]
  constructor
  · rintro ⟨pick, hp, ⟨⟨h1, h2⟩, h3⟩, hN⟩
    exact ⟨⟨pick, hp, ⟨h1, h3⟩, hN⟩, by rw [Option.some.inj hN] at h2; simpa [readRow] using h2⟩
  · rintro ⟨⟨pick, hp, ⟨h1, h3⟩, hN⟩, ho⟩
    exact ⟨pick, hp, ⟨⟨h1, by rw [Option.some.inj hN]; simpa [readRow] using ho⟩, h3⟩, hN⟩

/-- The model's two-entity step of `Core₃ₐ` is the update or create of its parent's part, then the
create of its child's part with the parent's row as its owner, each where its guards hold. -/
theorem succ2_split {M : Model} {m : Nat} {s : State} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoAct M a o k eo) (hne : a.ent ≠ o.ent)
    (ja : Nat) (t : State) :
    (∃ l, (l, t) ∈ M.succ2 m s a ja o) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ i ∈ a.slots s,
        parentCond M s (mainAct a) i e.baseOwners = true ∧
        ∃ r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i),
        ∃ j ∈ (childAct a o).slots s,
        ∃ r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
            (fillOwners eo.keys [i]) (s.row o.ent j),
          t = (s.put a.ent i r1).put o.ent j r2 := by
  obtain ⟨key, hkey, hkp, hko⟩ := h.key
  have hmain := mainAct_mem ha h.other
  have hfill : ∀ i, fillOwners eo.keys [i] = eo.baseOwners.set k (some i) := fun i =>
    fill_set eo.keys k i hkey hko h.opt
  have hchild : ∀ i j r2, r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
      (fillOwners eo.keys [i]) (s.row o.ent j) ↔
        (∃ q ∈ product (forksOf eo []), r2 = createdRow eo (eo.baseOwners.set k (some i)) q) ∧
          rowHolds r2 (otherReads a) = true := by
    intro i j r2
    rw [mem_post_childG (c := paramAct (childAct a o)) (by simp [paramAct, childAct, h.okind])
      (by simp [paramAct, childAct, h.owrites, childWrites]), hfill, rowHolds_childAct]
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
  have hpost2 : ∀ e i j r1 r2,
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
          (M.parentVal s a.ent) (M.parentVal s o.ent) e.baseOwners eo.baseOwners i j
          (s.row a.ent i) (s.row o.ent j) ↔
        (parentCond M s (mainAct a) i e.baseOwners = true ∧
          r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i)) ∧
        r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
            (fillOwners eo.keys [i]) (s.row o.ent j) := by
    intro e i j r1 r2
    rw [mem_post2_other (holdsO := fun y => rowHolds y (otherReads a))
      (fun x y => guardHolds_split M s a.ent i j x y h.otherQ),
      mem_post2 (a := mainAct a) (holds1 := M.guardHolds s a.ent i none) h.kind_ne
      (h.copies.main) h.okind h.owrites h.link
      (fun x y g hg => guardHolds_noOther M s a.ent i _ x (hguards g hg) (h3.noAlong hmain g hg)), hchild, hmpost e i r1]
    simp only [readRow, h.okind, ↓reduceIte, and_assoc]
  unfold Model.succ2 Model.succ2R
  rw [h.oent]
  cases he : M.ents[a.ent]? with
  | none => simp
  | some e =>
    have hso := skip_owners (s := s) h.opt
    have hsu := main_owners h3 ha h he s
    simp only [Model.linkOk, h.link, childOk, h.okind, h.kind_ne, ↓reduceIte, Bool.not_true,
      reduceCtorEq, decide_false, Bool.false_and, Bool.or_false, Bool.false_eq_true,
      hso, hsu, List.mem_flatMap, List.mem_map, List.mem_singleton, exists_eq_left,
      Option.some.injEq, exists_eq_left']
    have hsl : Kind.create.slots o.ent s = (childAct a o).slots s := by
      simp only [Kind.slots, Act.slots, childAct, h.okind]
    rw [hsl]
    constructor
    · rintro ⟨l, i, hi, j, hj, ⟨r1, r2⟩, hp, heq⟩
      obtain ⟨⟨hpc, hr1⟩, hr2⟩ := (hpost2 e i j r1 r2).mp hp
      simp only [Prod.mk.injEq] at heq
      exact ⟨i, hi, hpc, r1, hr1, j, hj, r2, hr2, heq.2.symm⟩
    · rintro ⟨i, hi, hpc, r1, hr1, j, hj, r2, hr2, rfl⟩
      exact ⟨_, i, hi, j, hj, (r1, r2), (hpost2 e i j r1 r2).mpr ⟨⟨hpc, hr1⟩, hr2⟩, rfl⟩

/-! ## The child's writes, their guards read as its own -/

theorem options_childW {m : Nat} {cols : List Col} {r : Row} {read : Src → Option Val}
    (w : Write) :
    Write.options m cols r read { w with choices := w.choices.map fun c =>
        { c with guard := c.guard.map otherToParam } } =
      (w.options m cols r read).map fun (v, g) => (v, g.map otherToParam) := by
  unfold Write.options
  simp only [List.flatMap_map, List.map_flatMap]
  apply flatMap_congr_mem
  intro c _
  split
  · simp
  · split
    · split <;> simp
    · split
      · split <;> simp [List.map_map, Function.comp_def]
      · simp

theorem writeOpts_childW (ws : List Write) (m : Nat) (e : Ent) (r start : Row)
    (pv : Row → Nat → Nat → Option Val) :
    writeOpts .update (childWrites ws) m e r start pv =
      (writeOpts .update ws m e r start pv).map fun (c, xs) =>
        (c, xs.map fun (v, g) => (v, g.map otherToParam)) := by
  simp only [writeOpts, reduceCtorEq, ↓reduceIte, List.append_nil, childWrites, List.map_map]
  apply List.map_congr_left
  intro w _
  simp only [Function.comp_apply]
  rw [options_childW]

theorem product_mapG (f : Option Guard → Option Guard) :
    ∀ (opts : List (Nat × List (Val × Option Guard))),
      product (opts.map fun (c, xs) => (c, xs.map fun (v, g) => (v, f g))) =
        (product opts).map (List.map fun (c, v, g) => (c, v, f g))
  | [] => rfl
  | (c, xs) :: opts => by
    simp only [List.map_cons, product, product_mapG f opts, List.flatMap_map, List.map_flatMap,
      List.map_map]
    rfl

theorem pickRow_mapG (f : Option Guard → Option Guard) (r : Row)
    (q : List (Nat × Val × Option Guard)) :
    pickRow r (q.map fun (c, v, g) => (c, v, f g)) = pickRow r q := by
  simp only [pickRow, List.foldl_map]

theorem rowHolds_otherToParam (x : Row) (g : Guard) : rowHolds x (otherToParam g) = rowHolds x g := by
  simp only [rowHolds, otherToParam, List.all_map, Function.comp_def]

/-- An update of the child's row, its writes' guards read on the row. -/
theorem child_post {a : Act} {o : Other} {m : Nat} {eo : Ent} {s : State} {M : Model} {j : Nat}
    (hou : o.kind = .update)
    (hccp : ∀ w ∈ (childAct a o).writes, ∀ c ∈ w.choices, c.copy = none) (r2 : Row) :
    r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
        (s.row o.ent j) ↔
      (∃ q ∈ product (writeOpts .update o.writes m eo (s.row o.ent j) (s.row o.ent j)
          (M.parentVal s o.ent)),
        (q.all fun z => (z.2.2.map (rowHolds (s.row o.ent j))).getD true) = true ∧
        r2 = pickRow (s.row o.ent j) q) ∧ rowHolds (s.row o.ent j) (otherReads a) = true := by
  have hk : (paramAct (childAct a o)).kind = .update := by simp [paramAct, childAct, hou]
  have hcp : ∀ w ∈ o.writes, ∀ c ∈ w.choices, c.copy = none := by
    intro w hw c hc
    exact hccp _ (List.mem_map_of_mem hw) { c with guard := c.guard.map otherToParam }
      (List.mem_map.mpr ⟨c, hc, rfl⟩)
  rw [mem_post_nc (a := paramAct (childAct a o)) (by rw [hk]; decide) hccp]
  simp only [show (paramAct (childAct a o)).kind = .update from hk,
    show (paramAct (childAct a o)).writes = childWrites o.writes from rfl, startRow,
    rowHolds_childAct, readRow, reduceCtorEq, ↓reduceIte]
  rw [writeOpts_childW, product_mapG, writeOpts_read (ws := o.writes)
    (pv' := M.parentVal s o.ent) (start' := s.row o.ent j) hcp]
  have hall : ∀ q : List (Nat × Val × Option Guard),
      ((q.map fun (c, v, g) => (c, v, g.map otherToParam)).all fun z =>
        (z.2.2.map (rowHolds (s.row o.ent j))).getD true) =
      (q.all fun z => (z.2.2.map (rowHolds (s.row o.ent j))).getD true) := by
    intro q
    simp only [List.all_map, Function.comp_def]
    apply all_congr_mem'
    rintro ⟨c, v, g⟩ _
    cases g <;> simp [rowHolds_otherToParam]
  simp only [List.mem_map]
  constructor
  · rintro ⟨_, ⟨q, hq, rfl⟩, hg, hqg, rfl⟩
    exact ⟨⟨q, hq, (hall q) ▸ hqg, pickRow_mapG _ _ _⟩, hg⟩
  · rintro ⟨⟨q, hq, hqg, rfl⟩, hg⟩
    exact ⟨_, ⟨q, hq, rfl⟩, hg, (hall q).symm ▸ hqg, (pickRow_mapG _ _ _).symm⟩

/-- The model's two-entity step of `Core₃ₐ` that updates a row and a child naming it is the update
of its parent's part, then the update of its child's part, a child of the parent's slot, each where
its guards hold. -/
theorem succ2_splitU {M : Model} {m : Nat} {s : State} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActU M a o k eo) (ja : Nat) (t : State) :
    (∃ l, (l, t) ∈ M.succ2 m s a ja o) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ i ∈ a.slots s,
        parentCond M s (mainAct a) i e.baseOwners = true ∧
        ∃ r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i),
        ∃ j ∈ (childAct a o).slots s, (s.row o.ent j).owners.getD k none = some i ∧
        ∃ r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j),
          t = (s.put a.ent i r1).put o.ent j r2 := by
  have hmain := mainAct_mem ha h.other
  have hchildm := childAct_mem ha h.other
  have hccp := h.copies.child
  have hchild : ∀ j r2, r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
      eo.baseOwners (s.row o.ent j) ↔
        (∃ q ∈ product (writeOpts .update o.writes m eo (s.row o.ent j) (s.row o.ent j)
          (M.parentVal s o.ent)),
          (q.all fun z => (z.2.2.map (rowHolds (s.row o.ent j))).getD true) = true ∧
          r2 = pickRow (s.row o.ent j) q) ∧ rowHolds (s.row o.ent j) (otherReads a) = true :=
    fun j r2 => child_post h.okind hccp r2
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
  have hpost2 : ∀ e i j r1 r2,
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
          (M.parentVal s a.ent) (M.parentVal s o.ent) e.baseOwners eo.baseOwners i j
          (s.row a.ent i) (s.row o.ent j) ↔
        (parentCond M s (mainAct a) i e.baseOwners = true ∧
          r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i)) ∧
        r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j) := by
    intro e i j r1 r2
    rw [mem_post2_other (holdsO := fun y => rowHolds y (otherReads a))
      (fun x y => guardHolds_split M s a.ent i j x y h.otherQ),
      mem_post2U (a := mainAct a) (holds1 := M.guardHolds s a.ent i none) (holdsC := rowHolds)
      h.kind (h.copies.main) h.okind
      (fun x y w hw c hc g hg => guardHolds_other_row M s a.ent i j x y (h.guards w hw c hc g hg))
      h.link
      (fun x y g hg => guardHolds_noOther M s a.ent i _ x (hguards g hg) (h3.noAlong hmain g hg)), hchild, hmpost e i r1]
    simp only [readRow, h.okind, reduceCtorEq, ↓reduceIte, and_assoc]
  unfold Model.succ2 Model.succ2R
  rw [h.oent]
  cases he : M.ents[a.ent]? with
  | none => simp
  | some e =>
    have hsu : ownerChoicesSkip .update e s none a.readsParent = [e.baseOwners] := by
      simp [ownerChoicesSkip]
    have hso : ownerChoicesSkip .update eo s (some k) = [eo.baseOwners] := by
      simp [ownerChoicesSkip]
    simp only [Model.linkOk, h.link, childOk, h.okind, h.kind, ↓reduceIte, reduceCtorEq,
      decide_false, Bool.false_and, Bool.or_false, Bool.false_eq_true,
      hso, hsu, List.mem_flatMap, List.mem_map, List.mem_singleton, exists_eq_left,
      Option.some.injEq, exists_eq_left', Bool.not_eq_true', beq_eq_false_iff_ne, ne_eq,
      Bool.not_eq_eq_eq_not, Bool.not_true]
    have hsl : Kind.update.slots o.ent s = (childAct a o).slots s := by
      simp only [Kind.slots, Act.slots, childAct, h.okind]
    rw [hsl]
    constructor
    · rintro ⟨l, i, hi, j, hj, hm⟩
      split at hm
      · simp at hm
      rename_i hown
      simp only [Classical.not_not] at hown
      simp only [hsu, hso, List.flatMap_cons, List.flatMap_nil, List.append_nil,
        List.mem_map] at hm
      obtain ⟨⟨r1, r2⟩, hp, heq⟩ := hm
      obtain ⟨⟨hpc, hr1⟩, hr2⟩ := (hpost2 e i j r1 r2).mp hp
      simp only [Prod.mk.injEq] at heq
      exact ⟨i, hi, hpc, r1, hr1, j, hj, hown, r2, hr2, heq.2.symm⟩
    · rintro ⟨i, hi, hpc, r1, hr1, j, hj, hown, r2, hr2, rfl⟩
      refine ⟨{ act := ja, slot := i, slot2 := some j }, i, hi, j, hj, ?_⟩
      rw [if_neg (Classical.not_not.mpr hown)]
      simp only [hsu, hso, List.flatMap_cons, List.flatMap_nil, List.append_nil, List.mem_map]
      exact ⟨(r1, r2), (hpost2 e i j r1 r2).mpr ⟨⟨hpc, hr1⟩, hr2⟩, rfl⟩

/-! ## A step that deletes a row and updates a child -/

/-- The two-entity step of `Core₃ₐ` that deletes a row and updates a child: its row pairs are the
delete of its main row and an update of the child's. -/
theorem mem_post2D {a : Act} {o : Other} {m : Nat} {e eo : Ent}
    {holds2 : Row → Row → Guard → Bool} {holds1 holdsC : Row → Guard → Bool}
    {pv1 pv2 : Row → Nat → Nat → Option Val} {os oos : List (Option Nat)} {i j : Nat} {r ro : Row}
    {k : Nat} (hk : a.kind = .delete) (hou : o.kind = .update)
    (hh2 : ∀ x y, ∀ w ∈ o.writes, ∀ c ∈ w.choices, ∀ g, c.guard = some g → holds2 x y g = holdsC y g)
    (hl : o.link = .parentOf k) (hh : ∀ x y, holds2 x y a.guard = holds1 x a.guard)
    (n1 n2 : Row) :
    (n1, n2) ∈ a.post2 o m e eo holds2 pv1 pv2 os oos i j r ro ↔
      n1 ∈ a.post m e holds1 pv1 os r ∧
      ∃ q ∈ product (writeOpts .update o.writes m eo ro ro pv2),
        (q.all fun z => (z.2.2.map (holdsC ro)).getD true) = true ∧ n2 = pickRow ro q := by
  have hstart : a.starts2 o e eo os oos i j r ro = (startRow .delete e os r, ro) := by
    unfold Act.starts2
    simp only [hl, hk, hou, startRow, reduceCtorEq, decide_false, Bool.or_self,
      Bool.false_eq_true, ↓reduceIte]
  have ho1 : (writeOpts a.kind a.writes m e r (a.starts2 o e eo os oos i j r ro).1 pv1).map
      (fun (c, x) => ((true, c), x)) = [] := by
    simp [writeOpts, hk]
  have ho2 : (writeOpts o.kind o.writes m eo ro (a.starts2 o e eo os oos i j r ro).2 pv2).map
      (fun (c, x) => ((false, c), x)) = tagOpts false (writeOpts .update o.writes m eo ro ro pv2) := by
    rw [hstart, hou]; rfl
  have hrows : ∀ q, a.rows2 o (a.starts2 o e eo os oos i j r ro) (tagPick false q) =
      (startRow .delete e os r, pickRow ro q) := by
    intro q
    rw [hstart]
    unfold Act.rows2
    dsimp only
    rw [if_pos hk, if_neg (by rw [hou]; decide), set_tagged false q]
    rfl
  have hq' : ∀ q ∈ product (writeOpts .update o.writes m eo ro ro pv2), ∀ x y,
      ((tagPick false q).all fun z => (z.2.2.map (holds2 x y)).getD true) =
        (q.all fun z => (z.2.2.map (holdsC y)).getD true) := by
    intro q hq x y
    simp only [tagPick, List.all_map, Function.comp_def]
    apply all_congr_mem'
    intro z hz
    cases hg : z.2.2 with
    | none => rfl
    | some g =>
      obtain ⟨w, hw, c, hc, hcg⟩ := writeOpts_guard hq z hz g hg
      simp only [Option.map_some, Option.getD_some, hh2 x y w hw c hc g hcg]
  unfold Act.post2 Act.post
  simp only []
  rw [ho1, ho2, List.nil_append, product2_tag, hk]
  simp only [List.mem_filterMap, List.mem_map, reduceCtorEq, ↓reduceIte]
  constructor
  · rintro ⟨_, ⟨q, hq, rfl⟩, hn⟩
    rw [hrows, hq' q hq, hh] at hn
    simp only [Option.ite_none_right_eq_some, Option.some.injEq,
      Prod.mk.injEq, Bool.and_eq_true] at hn
    obtain ⟨⟨hg, hqg⟩, rfl, rfl⟩ := hn
    refine ⟨?_, q, hq, by simpa [hou] using hqg, rfl⟩
    simp [hg, startRow]
  · rintro ⟨hn1, q, hq, hqg, rfl⟩
    refine ⟨_, ⟨q, hq, rfl⟩, ?_⟩
    rw [hrows, hq' q hq, hh]
    split at hn1
    · rename_i hg
      simp only [List.mem_singleton] at hn1
      subst hn1
      simp [hg, startRow, hqg, hou]
    · cases hn1

theorem deleteOkExcept_none (M : Model) (s : State) (p i : Nat) :
    M.deleteOkExcept s p i none = M.deleteOk s p i := by
  unfold Model.deleteOkExcept Model.deleteOk
  apply all_congr_mem'
  rintro ⟨c, ci⟩ -
  apply all_congr_mem'
  rintro ⟨k, ki⟩ -
  simp only [Option.some_ne_none, beq_iff_eq, reduceCtorEq, decide_false, Bool.or_false]
  congr 1
  rw [all_range _ { ex := .absent, vals := [] } (s.rows ci)]
  apply all_congr_mem'
  intro j _
  have : (none == some (ci, j)) = false := rfl
  rw [this, Bool.or_false]
  rfl

/-- The model's two-entity step of `Core₃ₐ` that deletes a row and updates a child naming it is the
delete of its parent's part, then the update of its child's part, a child of the parent's slot, each where
its guards hold. -/
theorem succ2_splitD {M : Model} {m : Nat} {s : State} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoActD M a o k eo) (ja : Nat) (t : State) :
    (∃ l, (l, t) ∈ M.succ2 m s a ja o) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ i ∈ a.slots s, M.deleteOk s a.ent i = true ∧
        parentCond M s (mainAct a) i e.baseOwners = true ∧
        ∃ r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i),
        ∃ j ∈ (childAct a o).slots s, (s.row o.ent j).owners.getD k none = some i ∧
        ∃ r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j),
          t = (s.put a.ent i r1).put o.ent j r2 := by
  have hmain := mainAct_mem ha h.other
  have hchildm := childAct_mem ha h.other
  have hccp := h.copies.child
  have hchild : ∀ j r2, r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
      eo.baseOwners (s.row o.ent j) ↔
        (∃ q ∈ product (writeOpts .update o.writes m eo (s.row o.ent j) (s.row o.ent j)
          (M.parentVal s o.ent)),
          (q.all fun z => (z.2.2.map (rowHolds (s.row o.ent j))).getD true) = true ∧
          r2 = pickRow (s.row o.ent j) q) ∧ rowHolds (s.row o.ent j) (otherReads a) = true :=
    fun j r2 => child_post h.okind hccp r2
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
  have hpost2 : ∀ e i j r1 r2,
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
          (M.parentVal s a.ent) (M.parentVal s o.ent) e.baseOwners eo.baseOwners i j
          (s.row a.ent i) (s.row o.ent j) ↔
        (parentCond M s (mainAct a) i e.baseOwners = true ∧
          r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
            (s.row a.ent i)) ∧
        r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none) eo.baseOwners
            (s.row o.ent j) := by
    intro e i j r1 r2
    rw [mem_post2_other (holdsO := fun y => rowHolds y (otherReads a))
      (fun x y => guardHolds_split M s a.ent i j x y h.otherQ),
      mem_post2D (a := mainAct a) (holds1 := M.guardHolds s a.ent i none) (holdsC := rowHolds)
      h.kind h.okind
      (fun x y w hw c hc g hg => guardHolds_other_row M s a.ent i j x y (h.guards w hw c hc g hg))
      h.link
      (fun x y => guardHolds_noOther M s a.ent i _ x (fun rd hrd => by
        simpa using (List.mem_filter.mp hrd).2) (h3.noAlong hmain _ (List.mem_cons_self ..))),
      hchild, hmpost e i r1]
    simp only [readRow, h.okind, reduceCtorEq, ↓reduceIte, and_assoc]
  unfold Model.succ2 Model.succ2R
  rw [h.oent]
  cases he : M.ents[a.ent]? with
  | none => simp
  | some e =>
    have hsu : ownerChoicesSkip .delete e s none a.readsParent = [e.baseOwners] := by
      simp [ownerChoicesSkip]
    have hso : ownerChoicesSkip .update eo s (some k) = [eo.baseOwners] := by
      simp [ownerChoicesSkip]
    simp only [Model.linkOk, h.link, childOk, h.okind, h.kind, ↓reduceIte, reduceCtorEq,
      decide_false, Bool.false_and, Bool.or_false, Bool.false_eq_true,
      hso, hsu, List.mem_flatMap, List.mem_map, List.mem_singleton, exists_eq_left,
      Option.some.injEq, exists_eq_left', Bool.not_eq_true', beq_eq_false_iff_ne, ne_eq,
      Bool.not_eq_eq_eq_not, Bool.not_true]
    have hsl : Kind.update.slots o.ent s = (childAct a o).slots s := by
      simp only [Kind.slots, Act.slots, childAct, h.okind]
    rw [hsl]
    simp only [deleteOkExcept_none, decide_true, Bool.true_and]
    constructor
    · rintro ⟨l, i, hi, j, hj, hm⟩
      by_cases hown : (s.row o.ent j).owners.getD k none = some i
      · by_cases hd : M.deleteOk s a.ent i = true
        · simp only [hown, hd, beq_self_eq_true, Bool.not_true, Bool.false_or, Bool.false_eq_true,
            ↓reduceIte, hsu, hso, List.flatMap_cons, List.flatMap_nil, List.append_nil,
            List.mem_map] at hm
          obtain ⟨⟨r1, r2⟩, hp, heq⟩ := hm
          obtain ⟨⟨hpc, hr1⟩, hr2⟩ := (hpost2 e i j r1 r2).mp hp
          simp only [Prod.mk.injEq] at heq
          exact ⟨i, hi, hd, hpc, r1, hr1, j, hj, hown, r2, hr2, heq.2.symm⟩
        · simp [hd] at hm
      · simp at hm
        exact absurd (by simpa [List.getD_eq_getElem?_getD] using hm.1.1) hown
    · rintro ⟨i, hi, hd, hpc, r1, hr1, j, hj, hown, r2, hr2, rfl⟩
      refine ⟨{ act := ja, slot := i, slot2 := some j }, i, hi, j, hj, ?_⟩
      simp only [hown, hd, beq_self_eq_true, Bool.not_true, Bool.false_or, Bool.false_eq_true,
        ↓reduceIte, hsu, hso, List.flatMap_cons, List.flatMap_nil, List.append_nil, List.mem_map]
      exact ⟨(r1, r2), (hpost2 e i j r1 r2).mpr ⟨⟨hpc, hr1⟩, hr2⟩, rfl⟩

/-- The child's part's guard reads its own row alone, without quantifiers: no other row's read
and no quantifier can fail it. -/
theorem parentCond_childAct (M : Model) (s : State) {a : Act} (o : Other) (j : Nat)
    (os : List (Option Nat)) (hq : ∀ rd ∈ a.guard, rd.place = .other → rd.quants = []) :
    parentCond M s (childAct a o) j os = true := by
  simp [parentCond, otherCond, quantCond, childAct, otherToParam]
  intro x hx
  by_cases hp : x.place = .other
  · right; simp [hq x hx hp]
  · left; exact hp

end RdraIsh.Deep
