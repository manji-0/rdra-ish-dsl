import RdraIsh.Deep.Local3Bind
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The model's two-entity step as two one-row steps

docs/design/lean-deep-compile.md, "Core₃". A two-entity step of `Core₃ₐ` (an update or create of
a row that creates a child naming it, `twoOk`) forks its two rows apart (`mem_post2`): the main
row's successors are those of its step alone (`mainAct`), the child's those of a create of it
(`childAct`) with the main row as its owner.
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

/-- A guard without reads of the other row holds whatever that row is. -/
theorem guardHolds_noOther (M : Model) (s : State) (ent i : Nat) (other : Option (Nat × Row))
    (now : Row) {g : Guard} (h : ∀ rd ∈ g, rd.place ≠ .other) :
    M.guardHolds s ent i other now g = M.guardHolds s ent i none now g := by
  unfold Model.guardHolds
  apply all_congr_mem'
  intro rd hrd
  have hp := h rd hrd
  unfold Model.readHolds
  cases hpl : rd.place with
  | other => exact absurd hpl hp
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

/-- The facts `twoOk` gives of a two-entity step. -/
structure TwoAct (M : Model) (a : Act) (o : Other) (k : Nat) (eo : Ent) : Prop where
  other : a.other = some o
  kind : a.kind = .update ∨ a.kind = .create
  keys : a.kind = .create → ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys, kk.optional = true
  okind : o.kind = .create
  owrites : o.writes = []
  noOther : ∀ rd ∈ a.guard, rd.place ≠ .other
  link : o.link = .parentOf k
  oent : M.ents[o.ent]? = some eo
  key : ∃ key, eo.keys[k]? = some key ∧ key.parent = a.ent ∧ key.optional = false
  opt : ∀ ki kk, eo.keys[ki]? = some kk → ki ≠ k → kk.optional = true

theorem TwoAct.of {M : Model} {a : Act} {o : Other} (hao : a.other = some o)
    (h : twoOk M a = true) : ∃ k eo, TwoAct M a o k eo := by
  simp only [twoOk, hao] at h
  simp only [Bool.and_eq_true, beq_iff_eq, List.isEmpty_iff, List.all_eq_true, bne_iff_ne,
    ne_eq] at h
  obtain ⟨⟨⟨⟨hk0, hok⟩, how⟩, hno⟩, hl⟩ := h
  simp only [Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq] at hk0
  have hk : a.kind = .update ∨ a.kind = .create := hk0.imp id (·.1)
  have hkeys : a.kind = .create → ∀ e, M.ents[a.ent]? = some e → ∀ kk ∈ e.keys,
      kk.optional = true := by
    intro hc e he kk hkk
    rcases hk0 with hu | ⟨-, hall⟩
    · rw [hu] at hc; cases hc
    · rw [he] at hall
      simp only [Option.all_some, List.all_eq_true] at hall
      exact hall kk hkk
  split at hl
  · rename_i k ce hlk hce
    split at hl
    · rename_i key hkey
      simp only [Bool.and_eq_true, beq_iff_eq, Bool.not_eq_true', List.all_eq_true,
        Bool.or_eq_true] at hl
      obtain ⟨⟨hkp, hko⟩, hall⟩ := hl
      refine ⟨k, ce, hao, hk, hkeys, hok, how, hno, hlk, hce, ⟨key, hkey, hkp, hko⟩, ?_⟩
      intro ki kk hkk hne
      rcases hall (kk, ki) (List.mem_zipIdx_iff_getElem?.mpr hkk) with h | h
      · exact absurd (by simpa using h) hne
      · exact h
    · cases hl
  · cases hl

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
    obtain ⟨key, hkey, hko⟩ := h3.createParents (mainAct a) hmain hcr rd hrd ki hpl'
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
        ∃ q ∈ product (forksOf eo []), r2 = createdRow eo (eo.baseOwners.set k (some i)) q := by
    intro i j r2
    rw [mem_post_child (c := paramAct (childAct a o)) (by simp [paramAct, childAct, h.okind])
      (by simp [paramAct, childAct, h.owrites]) rfl rowHolds_nil, hfill]
    rfl
  have hmpost : ∀ e i r1, (r1 ∈ a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent)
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
  have hguards : ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place ≠ .other := by
    intro g hg rd hrd
    simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap] at hg
    rcases hg with rfl | ⟨w, hw, c, hc, hcg⟩
    · exact h.noOther rd hrd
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
    rw [mem_post2 (holds1 := M.guardHolds s a.ent i none) h.kind_ne
      (h3.copies (mainAct a) hmain) h.okind h.owrites h.link
      (fun x y g hg => guardHolds_noOther M s a.ent i _ x (hguards g hg)), hchild]
    exact and_congr_left' (hmpost e i r1)
  unfold Model.succ2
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

end RdraIsh.Deep
