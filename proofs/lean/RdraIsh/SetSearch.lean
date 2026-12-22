import RdraIsh.Search

/-!
# The liveness search on a set of states (native.md, N9, on the symbolic engine's set)

`symbolic/liveness.rs::accepts` decides `□(trig ⇒ ◇goal)` at one binding on the reachable set
`R` as a diagram, with no graph and no component. This file states what it computes and proves
that it accepts exactly when the search of Search.lean does (`setAccepts_iff`), so its verdict
is the one of D21 (`liveHolds_iff_not_setAccepts`).

- **`into`** grows a set backward inside `A` from `T` (`Grow`). When no step of `A` leads into
  it from outside, it holds exactly the states of `A` with a path inside `A` into `T`
  (`grow_iff`). The deadlock reader and `can_reach` read the same closure.
- **The loop** starts at `N`, the reachable goal-free states, and applies `round`: keep the
  states with a step to another state of the set, then, per fair instance `f`, those with a
  path inside the set to a state where `f` is disabled or steps inside the set. When a round
  drops nothing, the set is the greatest one with `Holding` (`loop_iff`).
- **The verdict**: a state of `Holding` reaches a fair component (`Holding.fairComp`), since a
  finite set holds a component no step of the set leaves, and a fair component is `Holding`
  (`FairComp.holding`).

That `pre` and `pre_moving` return the pre-images they name, and that the relations of the
engine are the steps on `R` (`SymCert.step_iff_learned`), is not proved here.
-/

namespace RdraIsh

universe u v w

/-! ## The backward closure -/

section Grow

variable {σ : Type u}

/-- A step of `E` between two states of `A`. -/
def Within (E : σ → σ → Prop) (A : σ → Prop) (a b : σ) : Prop := A a ∧ A b ∧ E a b

/-- What the loop of `into` holds at some point: `T`, or a set it held with states of `A` that
step into it. -/
inductive Grow (E : σ → σ → Prop) (A T : σ → Prop) : (σ → Prop) → Prop
  | start : Grow E A T T
  | join {X Y : σ → Prop} : Grow E A T X → (∀ s, X s → Y s) →
      (∀ s, Y s → X s ∨ (A s ∧ ∃ t, E s t ∧ X t)) → Grow E A T Y

/-- When the loop stops, no state of `A` outside the set steps into it, and the set is the
states of `A` with a path inside `A` into `T`. -/
theorem grow_iff {E : σ → σ → Prop} {A T X : σ → Prop} (hT : ∀ s, T s → A s)
    (h : Grow E A T X) (hstop : ∀ s t, A s → E s t → X t → X s) :
    ∀ s, X s ↔ ∃ t, T t ∧ Star (Within E A) s t := by
  have sound : (∀ s, X s → A s ∧ ∃ t, T t ∧ Star (Within E A) s t) ∧ ∀ s, T s → X s := by
    clear hstop
    induction h with
    | start => exact ⟨fun s hs => ⟨hT s hs, s, hs, .refl s⟩, fun _ hs => hs⟩
    | @join X Y _ hsub hnew ih =>
      refine ⟨fun s hs => ?_, fun s hs => hsub s (ih.2 s hs)⟩
      rcases hnew s hs with hx | ⟨ha, t, he, hx⟩
      · exact ih.1 s hx
      · obtain ⟨hat, u, hu, hp⟩ := ih.1 t hx
        exact ⟨ha, u, hu, hp.head ⟨ha, hat, he⟩⟩
  intro s
  refine ⟨fun hs => (sound.1 s hs).2, ?_⟩
  rintro ⟨t, ht, hp⟩
  have back : ∀ y, Star (Within E A) s y → X y → X s := by
    intro y hy
    induction hy with
    | refl => exact id
    | tail _ he ih => exact fun hz => ih (hstop _ _ he.1 he.2.2 hz)
  exact back t hp (sound.2 t ht)

/-- A step that stays where it is adds no path. -/
theorem star_moving {E : σ → σ → Prop} {s t : σ} :
    Star E s t ↔ Star (fun a b => b ≠ a ∧ E a b) s t := by
  constructor
  · intro h
    induction h with
    | refl => exact .refl _
    | @tail b c _ he ih =>
      by_cases hc : c = b
      · rw [hc]; exact ih
      · exact ih.tail ⟨hc, he⟩
  · intro h
    induction h with
    | refl => exact .refl _
    | tail _ he ih => exact ih.tail he.2

theorem Star.mono {E E' : σ → σ → Prop} (h : ∀ a b, E a b → E' a b) {s t : σ}
    (p : Star E s t) : Star E' s t := by
  induction p with
  | refl => exact .refl _
  | tail _ he ih => exact ih.tail (h _ _ he)

end Grow

/-! ## A component no step leaves -/

section Terminal

variable {σ : Type u}

open Classical in
/-- The states of `L` that `p` holds at. -/
noncomputable def size (L : List σ) (p : σ → Prop) : Nat := L.countP fun x => decide (p x)

theorem size_le {L : List σ} {p q : σ → Prop} (h : ∀ x, p x → q x) : size L p ≤ size L q := by
  unfold size
  exact List.countP_mono_left fun x _ hx => by simpa using h x (by simpa using hx)

theorem size_lt {p q : σ → Prop} (h : ∀ x, p x → q x) {y : σ} (hq : q y) (hp : ¬ p y) :
    ∀ {L : List σ}, y ∈ L → size L p < size L q
  | x :: L, hy => by
    have hle : size L p ≤ size L q := size_le h
    unfold size at hle ⊢
    rw [List.countP_cons, List.countP_cons]
    rcases List.mem_cons.mp hy with rfl | hy
    · simp only [hq, hp, decide_true, decide_false, ite_true, Bool.false_eq_true, ite_false]
      omega
    · have ih := size_lt h hq hp hy
      unfold size at ih
      by_cases hpx : p x
      · simp only [hpx, h x hpx, decide_true, ite_true]; omega
      · simp only [hpx, decide_false, Bool.false_eq_true, ite_false]; omega

/-- From a state of a finite set some path leads to a state every path from which leads back. -/
theorem exists_terminal {E : σ → σ → Prop} (L : List σ) :
    ∀ (k : Nat) (s : σ), (∀ u, Star E s u → u ∈ L) → size L (Star E s) ≤ k →
      ∃ e, Star E s e ∧ ∀ u, Star E e u → Star E u e
  | 0, s, hL, hk => by
    have : size L (fun _ => False) < size L (Star E s) :=
      size_lt (fun _ h => h.elim) (.refl s) id (hL s (.refl s))
    omega
  | k + 1, s, hL, hk => by
    by_cases ht : ∀ u, Star E s u → Star E u s
    · exact ⟨s, .refl s, ht⟩
    · obtain ⟨u, hu⟩ := Classical.not_forall.mp ht
      obtain ⟨hsu, hus⟩ := Classical.not_imp.mp hu
      have hlt : size L (Star E u) < size L (Star E s) :=
        size_lt (p := Star E u) (q := Star E s) (fun _ hx => hsu.trans hx) (.refl s) hus
          (hL s (.refl s))
      obtain ⟨e, he, hterm⟩ :=
        exists_terminal L k u (fun x hx => hL x (hsu.trans hx)) (by omega)
      exact ⟨e, hsu.trans he, hterm⟩

end Terminal

namespace LTS

variable {σ : Type u} {α : Type v} {Φ : Type w} {M : LTS σ α}
variable {inst : Φ → α → Prop} {stop trig goal : σ → Prop}

/-! ## The greatest set -/

/-- An edge of `E_N` between two states of `Z`. -/
def ZEdge (M : LTS σ α) (goal Z : σ → Prop) (a b : σ) : Prop := M.NEdge goal a b ∧ Z a ∧ Z b

/-- From `z`, a path inside `Z` leads to a state where `f` is disabled, or from which `f` steps
to a state of `Z`. -/
def Meets (M : LTS σ α) (inst : Φ → α → Prop) (goal Z : σ → Prop) (f : Φ) (z : σ) : Prop :=
  ∃ u, Star (M.ZEdge goal Z) z u ∧ Z u ∧ (¬ M.Enabled inst f u ∨ ∃ v, Z v ∧ M.Takes inst f u v)

/-- A set of reachable goal-free states each of which steps on inside it and meets every fair
instance inside it. -/
def Holding (M : LTS σ α) (inst : Φ → α → Prop) (goal Z : σ → Prop) : Prop :=
  ∀ z, Z z → M.Reach z ∧ ¬ goal z ∧ (∃ z', M.ZEdge goal Z z z') ∧ ∀ f, M.Meets inst goal Z f z

theorem ZEdge.mono {Y Z : σ → Prop} (h : ∀ s, Y s → Z s) {a b : σ} (he : M.ZEdge goal Y a b) :
    M.ZEdge goal Z a b := ⟨he.1, h _ he.2.1, h _ he.2.2⟩

theorem Meets.mono {Y Z : σ → Prop} (h : ∀ s, Y s → Z s) {f : Φ} {z : σ}
    (hm : M.Meets inst goal Y f z) : M.Meets inst goal Z f z :=
  let ⟨u, hp, hu, ho⟩ := hm
  ⟨u, hp.mono fun _ _ => ZEdge.mono h, h _ hu, ho.imp id fun ⟨v, hv, ht⟩ => ⟨v, h _ hv, ht⟩⟩

/-- A state of a `Holding` set reaches a fair component. -/
theorem Holding.fairComp (L : List σ) (hL : ∀ s, M.Reach s → s ∈ L) {Z : σ → Prop}
    (hZ : M.Holding inst goal Z) {z : σ} (hz : Z z) :
    ∃ e, Star (M.NEdge goal) z e ∧ M.FairComp inst goal e := by
  have inZ : ∀ {x}, Z x → ∀ u, Star (M.ZEdge goal Z) x u → Z u := fun hx u hu =>
    hu.keep (P := Z) (fun _ _ he => he.2.2) hx
  have toN : ∀ {x u}, Star (M.ZEdge goal Z) x u → Star (M.NEdge goal) x u := fun h =>
    h.mono fun _ _ he => he.1
  obtain ⟨e, hze, hterm⟩ := exists_terminal L _ z (fun u hu => hL u (hZ u (inZ hz u hu)).1)
    (Nat.le_refl _)
  have he := inZ hz e hze
  obtain ⟨hre, hge, ⟨z', hz'⟩, hmeet⟩ := hZ e he
  have same : ∀ u, Star (M.ZEdge goal Z) e u → M.SameComp goal e u := fun u hu =>
    ⟨toN hu, toN (hterm u hu)⟩
  refine ⟨e, toN hze, hre, hge, ⟨z', hz'.1.2.2.1, same z' (.single hz')⟩, fun f hall => ?_⟩
  obtain ⟨u, hu, hZu, hoff | ⟨v, hZv, ht⟩⟩ := hmeet f
  · exact absurd (hall u (same u hu)) hoff
  · have huv : M.ZEdge goal Z u v :=
      ⟨⟨(hZ u hZu).2.1, (hZ v hZv).2.1, ht.1, let ⟨a, _, ha⟩ := ht.2; ⟨a, ha⟩⟩, hZu, hZv⟩
    exact ⟨u, v, same u hu, same v (hu.tail huv), ht⟩

/-- The component of a fair component is `Holding`. -/
theorem FairComp.holding {e : σ} (h : M.FairComp inst goal e) :
    M.Holding inst goal (M.SameComp goal e) := by
  intro z hz
  have inside : ∀ {u}, Star (M.NEdge goal) z u → M.SameComp goal e u →
      Star (M.ZEdge goal (M.SameComp goal e)) z u := by
    intro u hp
    induction hp with
    | refl => exact fun _ => .refl _
    | @tail b c hb he ih =>
      intro hc
      have hbc : M.SameComp goal e b := ⟨hz.1.trans hb, hc.2.head he⟩
      exact (ih hbc).tail ⟨he, hbc, hc⟩
  refine ⟨hz.reach h.1, hz.goalFree h.2.1, ?_, fun f => ?_⟩
  · obtain ⟨v, hv, he⟩ := h.out hz
    exact ⟨v, he, hz, hv⟩
  · by_cases hall : ∀ u, M.SameComp goal e u → M.Enabled inst f u
    · obtain ⟨u, v, hu, hv, ht⟩ := h.2.2.2 f hall
      exact ⟨u, inside (hz.2.trans hu.1) hu, hu, .inr ⟨v, hv, ht⟩⟩
    · obtain ⟨u, hu⟩ := Classical.not_forall.mp hall
      obtain ⟨hu, hoff⟩ := Classical.not_imp.mp hu
      exact ⟨u, inside (hz.2.trans hu.1) hu, hu, .inl hoff⟩

/-! ## The loop -/

/-- The states of `Z` with a step to another state of `Z`. -/
def onward (M : LTS σ α) (goal Z : σ → Prop) (z : σ) : Prop := Z z ∧ ∃ z', M.ZEdge goal Z z z'

/-- The states of `Z` that meet `f` inside it. -/
def met (M : LTS σ α) (inst : Φ → α → Prop) (goal Z : σ → Prop) (f : Φ) (z : σ) : Prop :=
  Z z ∧ M.Meets inst goal Z f z

/-- One round: `onward`, then `met` for each fair instance in turn. -/
def round (M : LTS σ α) (inst : Φ → α → Prop) (goal : σ → Prop) (fs : List Φ)
    (Z : σ → Prop) : σ → Prop := fs.foldl (M.met inst goal) (M.onward goal Z)

/-- What the loop holds at some point: `N`, the reachable goal-free states, or a round's set. -/
inductive Loop (M : LTS σ α) (inst : Φ → α → Prop) (goal : σ → Prop) (fs : List Φ) :
    (σ → Prop) → Prop
  | start : Loop M inst goal fs fun s => M.Reach s ∧ ¬ goal s
  | next {Z : σ → Prop} : Loop M inst goal fs Z → Loop M inst goal fs (M.round inst goal fs Z)

theorem fold_sub : ∀ (fs : List Φ) (Y : σ → Prop) (s : σ),
    fs.foldl (M.met inst goal) Y s → Y s
  | [], _, _, h => h
  | f :: fs, Y, s, h => (fold_sub fs (M.met inst goal Y f) s h).1

/-- A round that drops nothing found every instance met. -/
theorem fold_fixed {Z : σ → Prop} : ∀ (fs : List Φ) (Y : σ → Prop), (∀ s, Y s → Z s) →
    (∀ s, Z s → fs.foldl (M.met inst goal) Y s) →
      ∀ f, f ∈ fs → ∀ s, Z s → M.Meets inst goal Z f s
  | [], _, _, _, _, hf => nomatch hf
  | g :: fs, Y, hY, hZ, f, hf => by
    have hYZ : Y = Z := funext fun s =>
      propext ⟨hY s, fun hs => (fold_sub fs _ s (hZ s hs)).1⟩
    rcases List.mem_cons.mp hf with rfl | hf
    · intro s hs
      have := (fold_sub fs _ s (hZ s hs)).2
      rwa [hYZ] at this
    · exact fold_fixed fs (M.met inst goal Y g) (fun s hs => hY s hs.1) hZ f hf

/-- A round keeps every `Holding` subset. -/
theorem Holding.round {Y Z : σ → Prop} (hY : M.Holding inst goal Y) (h : ∀ s, Y s → Z s)
    (fs : List Φ) : ∀ s, Y s → M.round inst goal fs Z s := by
  have fold : ∀ (fs : List Φ) (X : σ → Prop), (∀ s, Y s → X s) →
      ∀ s, Y s → fs.foldl (M.met inst goal) X s := by
    intro fs
    induction fs with
    | nil => exact fun _ h => h
    | cons f fs ih =>
      exact fun X hX => ih _ fun s hs => ⟨hX s hs, ((hY s hs).2.2.2 f).mono hX⟩
  exact fold fs _ fun s hs => ⟨h s hs, let ⟨z', hz'⟩ := (hY s hs).2.2.1; ⟨z', hz'.mono h⟩⟩

/-- **The loop.** When a round drops nothing, the set is the greatest `Holding` one. `fs` lists
every fair instance some reachable state enables, as the code lists those with a learned move. -/
theorem loop_iff {fs : List Φ} (hfs : ∀ f s, M.Reach s → M.Enabled inst f s → f ∈ fs)
    {Z : σ → Prop} (hl : Loop M inst goal fs Z) (hfix : ∀ s, Z s → M.round inst goal fs Z s) :
    ∀ s, Z s ↔ ∃ Y, M.Holding inst goal Y ∧ Y s := by
  have hN : (∀ s, Z s → M.Reach s ∧ ¬ goal s) ∧
      ∀ Y, M.Holding inst goal Y → ∀ s, Y s → Z s := by
    clear hfix
    induction hl with
    | start => exact ⟨fun _ h => h, fun Y hY s hs => ⟨(hY s hs).1, (hY s hs).2.1⟩⟩
    | next _ ih =>
      exact ⟨fun s hs => ih.1 s (fold_sub fs _ s hs).1, fun Y hY => hY.round (ih.2 Y hY) fs⟩
  intro s
  refine ⟨fun hs => ⟨Z, fun z hz => ⟨(hN.1 z hz).1, (hN.1 z hz).2,
    (fold_sub fs _ z (hfix z hz)).2, fun f => ?_⟩, hs⟩, fun ⟨Y, hY, hYs⟩ => hN.2 Y hY s hYs⟩
  by_cases hf : f ∈ fs
  · exact fold_fixed fs _ (fun s hs => hs.1) hfix f hf z hz
  · exact ⟨z, .refl z, hz, .inl fun hen => hf (hfs f z (hN.1 z hz).1 hen)⟩

/-! ## The verdict -/

/-- The search on sets accepts: a reachable state where the trigger holds and the goal fails has
a path of `E_N` into a stop or into the loop's set `Z`. -/
def SetAccepts (M : LTS σ α) (inst : Φ → α → Prop) (stop trig goal Z : σ → Prop) : Prop :=
  ∃ s e, M.Reach s ∧ trig s ∧ ¬ goal s ∧ Star (M.NEdge goal) s e ∧
    (M.IsStop inst stop goal e ∨ Z e)

/-- **N9 on sets.** On finitely many reachable states, with the set the loop ends at, the search
on sets accepts iff the search by fair components does. -/
theorem setAccepts_iff (L : List σ) (hL : ∀ s, M.Reach s → s ∈ L) {fs : List Φ}
    (hfs : ∀ f s, M.Reach s → M.Enabled inst f s → f ∈ fs) {Z : σ → Prop}
    (hl : Loop M inst goal fs Z) (hfix : ∀ s, Z s → M.round inst goal fs Z s) :
    M.SetAccepts inst stop trig goal Z ↔ M.Accepts inst stop trig goal := by
  constructor
  · rintro ⟨s, e, hr, ht, hg, hp, hs | hz⟩
    · exact ⟨s, e, hr, ht, hg, hp, .inl hs⟩
    · obtain ⟨Y, hY, hYe⟩ := (loop_iff hfs hl hfix e).1 hz
      obtain ⟨c, hc, hf⟩ := hY.fairComp L hL hYe
      exact ⟨s, c, hr, ht, hg, hp.trans hc, .inr hf⟩
  · rintro ⟨s, e, hr, ht, hg, hp, hs | hf⟩
    · exact ⟨s, e, hr, ht, hg, hp, .inl hs⟩
    · exact ⟨s, e, hr, ht, hg, hp, .inr ((loop_iff hfs hl hfix e).2
        ⟨_, hf.holding, .refl e, .refl e⟩)⟩

/-- **N9 on sets, the verdict.** The property holds under `Fair_P` and the stop rule (D21) iff
the search on sets does not accept. -/
theorem liveHolds_iff_not_setAccepts (L : List σ) (hL : ∀ s, M.Reach s → s ∈ L) {fs : List Φ}
    (hfs : ∀ f s, M.Reach s → M.Enabled inst f s → f ∈ fs) {Z : σ → Prop}
    (hl : Loop M inst goal fs Z) (hfix : ∀ s, Z s → M.round inst goal fs Z s) :
    M.LiveHolds (fun ρ => M.FairP inst ρ ∧ StopsOnly stop ρ) trig goal ↔
      ¬ M.SetAccepts inst stop trig goal Z := by
  rw [liveHolds_iff_not_accepts L hL, setAccepts_iff L hL hfs hl hfix]

/-- The path the code follows is inside `N` by any step, those that stay where they are
included: it is a path of `E_N`. -/
theorem star_within_iff {s e : σ} :
    Star (Within M.Next fun x => ¬ goal x) s e ↔ Star (M.NEdge goal) s e := by
  rw [star_moving]
  exact ⟨fun h => h.mono fun _ _ ⟨hne, ha, hb, hn⟩ => ⟨ha, hb, hne, hn⟩,
    fun h => h.mono fun _ _ ⟨ha, hb, hne, hn⟩ => ⟨hne, ha, hb, hn⟩⟩

end LTS

end RdraIsh
