import RdraIsh.Search
import RdraIsh.SetClosure

/-!
# The two liveness searches on a set of states (native.md, N24)

`symbolic/liveness.rs` decides `□(trig ⇒ ◇goal)` at one binding on `F`, the states a triggered
state reaches through goal-free states (`From`), with no graph and no component. Two searches
shrink `F` until a round drops nothing: `Search::layers`, forward, and `Search::fair_paths`,
backward. This file proves that each ends at a set that is empty exactly when `F` holds no fair
component (`forward_iff`, `backward_iff`), so the verdict is the one of the search by fair
components (`liveHolds_iff_loop`, on Search.lean's N9).

- **`Shrunk`** is any set the searches can hold: `F`, or what one operation leaves of such a
  set. The backward search starts from the last layer, so one inductive serves both.
- **Nothing fair is lost** (`Shrunk.keeps`): each operation keeps the component of a fair
  component.
- **What is left is fair**: in a finite set that every operation of one direction leaves whole,
  a component that no step leaves (backward) or enters (forward) is fair.
- **`Kept`** says which moves the searches may take: any part of the moves that holds each move
  on a cycle. `cyclic` drops moves by the values they write, and `Pruned.keeps_cycle` proves that
  it drops none on a cycle.

An operation only drops states, so a round that drops nothing left the set whole at each of its
operations: that is how `forward_iff` and `backward_iff` state the end of a search. That the set
operations compute the sets named here, and that the engine's relations are the steps on `R`
(`SymCert.step_iff_learned`), is not proved here.
-/

namespace RdraIsh

universe u v w x y

theorem Star.mono {σ : Type u} {E E' : σ → σ → Prop} (h : ∀ a b, E a b → E' a b) {s t : σ}
    (p : Star E s t) : Star E' s t := by
  induction p with
  | refl => exact .refl _
  | tail _ he ih => exact ih.tail (h _ _ he)

theorem Star.flip {σ : Type u} {E : σ → σ → Prop} {s t : σ} (p : Star E s t) :
    Star (fun a b => E b a) t s := by
  induction p with
  | refl => exact .refl _
  | tail _ he ih => exact (Star.single (E := fun a b => E b a) he).trans ih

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


/-! ## The moves on a cycle -/

/-- The moves `cyclic` still keeps after some rounds. A tuple `t` moves `a` to `b` (`Mv`), and
`Writes t c x y` says that it may take cell `c` from `x` to `y`. A round drops the tuples that
take a cell they read (`Reads`) from `x` to a `y` no kept tuples lead back from. -/
inductive Pruned {τ : Type u} {κ : Type v} {V : Type w} (Writes Reads : τ → κ → V → V → Prop) :
    (τ → Prop) → Prop
  | start : Pruned Writes Reads fun _ => True
  | next {K : τ → Prop} : Pruned Writes Reads K → Pruned Writes Reads fun t =>
      K t ∧ ∀ c x y, Reads t c x y → Star (fun x y => ∃ t, K t ∧ Writes t c x y) y x

/-- **No move on a cycle is dropped.** -/
theorem Pruned.keeps_cycle {σ : Type x} {τ : Type u} {κ : Type v} {V : Type w}
    {Mv : τ → σ → σ → Prop} {val : σ → κ → V} {Writes Reads : τ → κ → V → V → Prop}
    (hw : ∀ c, (∃ t x y, Reads t c x y) → ∀ t p q, Mv t p q →
      val q c = val p c ∨ Writes t c (val p c) (val q c))
    (hr : ∀ t a b c x y, Reads t c x y → Mv t a b → val a c = x ∧ val b c = y)
    {K : τ → Prop} (hK : Pruned Writes Reads K) :
    ∀ t a b, Mv t a b → Star (fun a b => ∃ t, Mv t a b) b a → K t := by
  induction hK with
  | start => exact fun _ _ _ _ _ => trivial
  | @next K _ ih =>
    refine fun t a b hm hback => ⟨ih t a b hm hback, fun c x y hc => ?_⟩
    obtain ⟨rfl, rfl⟩ := hr t a b c x y hc hm
    have along : ∀ q, Star (fun a b => ∃ t, Mv t a b) b q → Star (fun a b => ∃ t, Mv t a b) q a →
        Star (fun x y => ∃ t, K t ∧ Writes t c x y) (val b c) (val q c) := by
      intro q hq
      induction hq with
      | refl => exact fun _ => .refl _
      | @tail p q hbp he ihp =>
        intro hqa
        obtain ⟨t', hm'⟩ := he
        have hcyc := (hqa.tail ⟨t, hm⟩).trans hbp
        have hp := ihp ((Star.single ⟨t', hm'⟩).trans hqa)
        rcases hw c ⟨t, _, _, hc⟩ t' p q hm' with h | h
        · rw [h]; exact hp
        · exact hp.tail ⟨t', ih t' p q hm' hcyc, h⟩
    exact along a hback (.refl a)

namespace LTS

variable {σ : Type u} {α : Type v} {Φ : Type w} {M : LTS σ α}
variable {inst : Φ → α → Prop} {stop trig goal : σ → Prop}
variable {C : σ → σ → Prop} {T : Φ → σ → σ → Prop}

/-! ## The operations -/

/-- `C`, the moves the searches take, and `T`, those of each fair instance among them, are moves
that change the state, and hold each that lies on a cycle of goal-free states. -/
structure Kept (M : LTS σ α) (inst : Φ → α → Prop) (goal : σ → Prop) (C : σ → σ → Prop)
    (T : Φ → σ → σ → Prop) : Prop where
  move : ∀ {a b}, C a b → b ≠ a ∧ M.Next a b
  takes : ∀ {f a b}, T f a b → C a b ∧ M.Takes inst f a b
  cycle : ∀ {a b}, M.NEdge goal a b → Star (M.NEdge goal) b a → C a b
  fair : ∀ {f a b}, M.Takes inst f a b → M.NEdge goal a b → Star (M.NEdge goal) b a → T f a b

/-- The tuples `cyclic` keeps give such moves. `Mv t` holds the moves of tuple `t` that change the
state, and `own f` the tuples of the events of `f`. -/
theorem Kept.of_pruned {τ : Type x} {κ : Type y} {V : Type y}
    {Mv : τ → σ → σ → Prop} {own : Φ → τ → Prop} {val : σ → κ → V}
    {Writes Reads : τ → κ → V → V → Prop}
    (hn : ∀ a b, (b ≠ a ∧ M.Next a b) ↔ ∃ t, Mv t a b)
    (ht : ∀ f a b, M.Takes inst f a b ↔ ∃ t, own f t ∧ Mv t a b)
    (hw : ∀ c, (∃ t x y, Reads t c x y) → ∀ t p q, Mv t p q →
      val q c = val p c ∨ Writes t c (val p c) (val q c))
    (hr : ∀ t a b c x y, Reads t c x y → Mv t a b → val a c = x ∧ val b c = y)
    {K : τ → Prop} (hK : Pruned Writes Reads K) :
    M.Kept inst goal (fun a b => ∃ t, K t ∧ Mv t a b) (fun f a b => ∃ t, K t ∧ own f t ∧ Mv t a b)
    where
  move := fun ⟨t, _, hm⟩ => (hn _ _).2 ⟨t, hm⟩
  takes := fun ⟨t, hk, ho, hm⟩ => ⟨⟨t, hk, hm⟩, (ht _ _ _).2 ⟨t, ho, hm⟩⟩
  cycle := fun he hb =>
    let ⟨t, hm⟩ := (hn _ _).1 he.2.2
    ⟨t, hK.keeps_cycle hw hr t _ _ hm (hb.mono fun _ _ h => (hn _ _).1 h.2.2), hm⟩
  fair := fun hf _ hb =>
    let ⟨t, ho, hm⟩ := (ht _ _ _).1 hf
    ⟨t, hK.keeps_cycle hw hr t _ _ hm (hb.mono fun _ _ h => (hn _ _).1 h.2.2), ho, hm⟩

/-- A kept move between two states of `Z`. -/
def Inside (C : σ → σ → Prop) (Z : σ → Prop) (a b : σ) : Prop := C a b ∧ Z a ∧ Z b

/-- The states of `Z` with a path inside it to one where `f` is disabled, or from which `f`
steps inside it: `fair_paths`' closure per instance. -/
def metBack (M : LTS σ α) (inst : Φ → α → Prop) (C : σ → σ → Prop) (T : Φ → σ → σ → Prop)
    (f : Φ) (Z : σ → Prop) (z : σ) : Prop :=
  Z z ∧ ∃ u, Z u ∧ Star (Inside C Z) z u ∧ (¬ M.Enabled inst f u ∨ ∃ v, Z v ∧ T f u v)

/-- The states of `Z` that a path inside it reaches from one where `f` is disabled, or from one
that `f` steps to inside it: `layers`' closure per instance. -/
def metForth (M : LTS σ α) (inst : Φ → α → Prop) (C : σ → σ → Prop) (T : Φ → σ → σ → Prop)
    (f : Φ) (Z : σ → Prop) (z : σ) : Prop :=
  Z z ∧ ∃ v, Z v ∧ Star (Inside C Z) v z ∧ (¬ M.Enabled inst f v ∨ ∃ u, Z u ∧ T f u v)

/-- The states of `Z` with a kept move into `Z`, `fair_paths`' trim by `pre`. -/
def leaves (C : σ → σ → Prop) (Z : σ → Prop) (z : σ) : Prop := Z z ∧ ∃ z', Inside C Z z z'

/-- The states of `Z` that a kept move from `Z` enters, `fair_paths`' trim by `post`. -/
def entered (C : σ → σ → Prop) (Z : σ → Prop) (z : σ) : Prop := Z z ∧ ∃ z', Inside C Z z' z

/-- The states of `Z` a path inside it reaches after one move at least, `layers`' last step. -/
def moved (C : σ → σ → Prop) (Z : σ → Prop) (z : σ) : Prop :=
  Z z ∧ ∃ a b, Inside C Z a b ∧ Star (Inside C Z) b z

/-- What the searches hold at some point, from `F`. -/
inductive Shrunk (M : LTS σ α) (inst : Φ → α → Prop) (C : σ → σ → Prop) (T : Φ → σ → σ → Prop)
    (F : σ → Prop) : (σ → Prop) → Prop
  | start : Shrunk M inst C T F F
  | metBack (f : Φ) {Z} : Shrunk M inst C T F Z → Shrunk M inst C T F (M.metBack inst C T f Z)
  | metForth (f : Φ) {Z} : Shrunk M inst C T F Z → Shrunk M inst C T F (M.metForth inst C T f Z)
  | leaves {Z} : Shrunk M inst C T F Z → Shrunk M inst C T F (leaves C Z)
  | entered {Z} : Shrunk M inst C T F Z → Shrunk M inst C T F (entered C Z)
  | moved {Z} : Shrunk M inst C T F Z → Shrunk M inst C T F (moved C Z)

theorem Shrunk.sub {F Z : σ → Prop} (h : Shrunk M inst C T F Z) : ∀ s, Z s → F s := by
  induction h with
  | start => exact fun _ h => h
  | _ => rename_i ih; exact fun s hs => ih s hs.1

theorem Inside.mono {Y Z : σ → Prop} (h : ∀ s, Y s → Z s) (a b : σ) (he : Inside C Y a b) :
    Inside C Z a b := ⟨he.1, h _ he.2.1, h _ he.2.2⟩

/-! ## Nothing fair is lost -/

/-- Two states of a component are joined inside it by kept moves. -/
theorem Kept.joined (k : M.Kept inst goal C T) {e s t : σ} (hs : M.SameComp goal e s)
    (ht : M.SameComp goal e t) : Star (Inside C (M.SameComp goal e)) s t := by
  have go : ∀ {t}, Star (M.NEdge goal) s t → M.SameComp goal e t →
      Star (Inside C (M.SameComp goal e)) s t := by
    intro t hp
    induction hp with
    | refl => exact fun _ => .refl _
    | @tail b c hb he ih =>
      intro hc
      have hbc : M.SameComp goal e b := ⟨hs.1.trans hb, hc.2.head he⟩
      exact (ih hbc).tail ⟨k.cycle he (hc.2.trans hbc.1), hbc, hc⟩
  exact go (hs.2.trans ht.1) ht

/-- Every operation keeps the component of a fair component. -/
theorem Shrunk.keeps (k : M.Kept inst goal C T) {F : σ → Prop} {e : σ}
    (h : M.FairComp inst goal e) (hF : ∀ s, M.SameComp goal e s → F s) {Z : σ → Prop}
    (hz : Shrunk M inst C T F Z) : ∀ s, M.SameComp goal e s → Z s := by
  have meets : ∀ f, ∃ u v, M.SameComp goal e u ∧ M.SameComp goal e v ∧
      ((¬ M.Enabled inst f u ∧ v = u) ∨ T f u v) := by
    intro f
    by_cases hall : ∀ u, M.SameComp goal e u → M.Enabled inst f u
    · obtain ⟨u, v, hu, hv, ht⟩ := h.2.2.2 f hall
      have he : M.NEdge goal u v :=
        ⟨hu.goalFree h.2.1, hv.goalFree h.2.1, ht.1, let ⟨a, _, ha⟩ := ht.2; ⟨a, ha⟩⟩
      exact ⟨u, v, hu, hv, .inr (k.fair ht he (hv.2.trans hu.1))⟩
    · obtain ⟨u, hu⟩ := Classical.not_forall.mp hall
      obtain ⟨hu, hoff⟩ := Classical.not_imp.mp hu
      exact ⟨u, u, hu, hu, .inl ⟨hoff, rfl⟩⟩
  have after : ∀ {s}, M.SameComp goal e s → ∃ t, Inside C (M.SameComp goal e) s t := by
    intro s hs
    obtain ⟨t, ht, he⟩ := h.out hs
    exact ⟨t, k.cycle he (ht.2.trans hs.1), hs, ht⟩
  have before : ∀ {s}, M.SameComp goal e s → ∃ t, Inside C (M.SameComp goal e) t s := by
    intro s hs
    obtain ⟨t, he⟩ := after hs
    cases k.joined he.2.2 hs with
    | refl => exact absurd rfl (k.move he.1).1
    | tail _ hl => exact ⟨_, hl⟩
  induction hz with
  | start => exact hF
  | metBack f _ ih =>
    intro s hs
    obtain ⟨u, v, hu, hv, ho⟩ := meets f
    exact ⟨ih s hs, u, ih u hu, (k.joined hs hu).mono (Inside.mono ih),
      ho.imp (·.1) fun ht => ⟨v, ih v hv, ht⟩⟩
  | metForth f _ ih =>
    intro s hs
    obtain ⟨u, v, hu, hv, ho⟩ := meets f
    exact ⟨ih s hs, v, ih v hv, (k.joined hv hs).mono (Inside.mono ih),
      ho.imp (fun ⟨hoff, he⟩ => he ▸ hoff) fun ht => ⟨u, ih u hu, ht⟩⟩
  | leaves _ ih =>
    intro s hs
    obtain ⟨t, ht⟩ := after hs
    exact ⟨ih s hs, t, Inside.mono ih _ _ ht⟩
  | entered _ ih =>
    intro s hs
    obtain ⟨t, ht⟩ := before hs
    exact ⟨ih s hs, t, Inside.mono ih _ _ ht⟩
  | moved _ ih =>
    intro s hs
    obtain ⟨t, ht⟩ := before hs
    exact ⟨ih s hs, t, s, Inside.mono ih _ _ ht, .refl s⟩

/-! ## What is left is fair -/

section Fixed

variable {Z : σ → Prop} (k : M.Kept inst goal C T) (L : List σ) (hL : ∀ s, M.Reach s → s ∈ L)
  (hZ : ∀ s, Z s → M.Reach s ∧ ¬ goal s)

include k hZ in
theorem Inside.edge {a b : σ} (h : Inside C Z a b) : M.NEdge goal a b :=
  ⟨(hZ a h.2.1).2, (hZ b h.2.2).2, (k.move h.1).1, (k.move h.1).2⟩

include k hL hZ in
/-- A set that the backward operations leave whole holds a fair component, if any state. -/
theorem fixed_back (hmet : ∀ f s, Z s → M.metBack inst C T f Z s)
    (hleaves : ∀ s, Z s → leaves C Z s) {z : σ} (hz : Z z) : ∃ e, Z e ∧ M.FairComp inst goal e := by
  have inZ : ∀ {s t}, Z s → Star (Inside C Z) s t → Z t := fun hs p =>
    p.keep (P := Z) (fun _ _ he => he.2.2) hs
  have toN : ∀ {s t}, Star (Inside C Z) s t → Star (M.NEdge goal) s t := fun p =>
    p.mono fun _ _ he => he.edge k hZ
  obtain ⟨e, hze, hterm⟩ := exists_terminal L _ z (fun u hu => hL u (hZ u (inZ hz hu)).1)
    (Nat.le_refl _)
  have he := inZ hz hze
  have same : ∀ u, Star (Inside C Z) e u → M.SameComp goal e u := fun u hu =>
    ⟨toN hu, toN (hterm u hu)⟩
  obtain ⟨_, z', hz'⟩ := hleaves e he
  refine ⟨e, he, (hZ e he).1, (hZ e he).2, ⟨z', (k.move hz'.1).1, same z' (.single hz')⟩,
    fun f hall => ?_⟩
  obtain ⟨_, u, hu, hp, hoff | ⟨v, hv, ht⟩⟩ := hmet f e he
  · exact absurd (hall u (same u hp)) hoff
  · exact ⟨u, v, same u hp, same v (hp.tail ⟨(k.takes ht).1, hu, hv⟩), (k.takes ht).2⟩

include k hL hZ in
/-- A set that the forward operations leave whole holds a fair component, if any state. -/
theorem fixed_forth (hmet : ∀ f s, Z s → M.metForth inst C T f Z s)
    (hmoved : ∀ s, Z s → moved C Z s) {z : σ} (hz : Z z) : ∃ e, Z e ∧ M.FairComp inst goal e := by
  have inZ : ∀ {s t}, Z s → Star (fun a b => Inside C Z b a) s t → Z t := fun hs p =>
    p.keep (P := Z) (fun _ _ he => he.2.1) hs
  have toN : ∀ {s t}, Star (Inside C Z) s t → Star (M.NEdge goal) s t := fun p =>
    p.mono fun _ _ he => he.edge k hZ
  obtain ⟨e, hze, hterm⟩ := exists_terminal (E := fun a b => Inside C Z b a) L _ z
    (fun u hu => hL u (hZ u (inZ hz hu)).1) (Nat.le_refl _)
  have he := inZ hz hze
  have same : ∀ u, Star (Inside C Z) u e → M.SameComp goal e u := fun u hu =>
    ⟨toN (hterm u hu.flip).flip, toN hu⟩
  obtain ⟨_, a, b, hab, hb⟩ := hmoved e he
  have ha := same a ((Star.single hab).trans hb)
  have two : ∃ u, u ≠ e ∧ M.SameComp goal e u := by
    by_cases h : a = e
    · exact ⟨b, h ▸ (k.move hab.1).1, same b hb⟩
    · exact ⟨a, h, ha⟩
  refine ⟨e, he, (hZ e he).1, (hZ e he).2, two, fun f hall => ?_⟩
  obtain ⟨_, v, hv, hp, hoff | ⟨u, hu, ht⟩⟩ := hmet f e he
  · exact absurd (hall v (same v hp)) hoff
  · have huv : Inside C Z u v := ⟨(k.takes ht).1, hu, hv⟩
    exact ⟨u, v, same u ((Star.single huv).trans hp), same v hp, (k.takes ht).2⟩

end Fixed

/-! ## The verdict -/

/-- `F`: the states a triggered goal-free state reaches through goal-free states. -/
def From (M : LTS σ α) (trig goal : σ → Prop) (e : σ) : Prop :=
  ∃ s, M.Reach s ∧ trig s ∧ ¬ goal s ∧ Star (M.NEdge goal) s e

theorem From.reach {e : σ} (h : M.From trig goal e) : M.Reach e ∧ ¬ goal e := by
  obtain ⟨s, hr, _, hg, hp⟩ := h
  induction hp with
  | refl => exact ⟨hr, hg⟩
  | tail _ he ih => exact ⟨let ⟨_, ha⟩ := he.2.2.2; .step ih.1 ha, he.2.1⟩

variable {Z : σ → Prop} {fs : List Φ}

theorem Shrunk.fair (k : M.Kept inst goal C T) (hz : Shrunk M inst C T (M.From trig goal) Z)
    {e : σ} (hF : M.From trig goal e) (h : M.FairComp inst goal e) : Z e :=
  hz.keeps k h (fun _ hs => let ⟨s, hr, ht, hg, hp⟩ := hF; ⟨s, hr, ht, hg, hp.trans hs.1⟩) e
    ⟨.refl e, .refl e⟩

/-- **The fixpoint.** `fs` lists every fair instance some reachable state enables, as the code
lists those with a move. The set `fair_paths` ends at is empty iff `F` holds no fair
component. -/
theorem backward_iff (k : M.Kept inst goal C T) (L : List σ) (hL : ∀ s, M.Reach s → s ∈ L)
    (hfs : ∀ f s, M.Reach s → M.Enabled inst f s → f ∈ fs)
    (hz : Shrunk M inst C T (M.From trig goal) Z)
    (hmet : ∀ f, f ∈ fs → ∀ s, Z s → M.metBack inst C T f Z s)
    (hleaves : ∀ s, Z s → leaves C Z s) :
    (∃ s, Z s) ↔ ∃ e, M.From trig goal e ∧ M.FairComp inst goal e := by
  have hZ : ∀ s, Z s → M.Reach s ∧ ¬ goal s := fun s hs => (hz.sub s hs).reach
  refine ⟨fun ⟨s, hs⟩ => ?_, fun ⟨e, hF, h⟩ => ⟨e, hz.fair k hF h⟩⟩
  obtain ⟨e, he, h⟩ := fixed_back k L hL hZ (fun f s hs => by
    by_cases hf : f ∈ fs
    · exact hmet f hf s hs
    · exact ⟨hs, s, hs, .refl s, .inl fun hen => hf (hfs f s (hZ s hs).1 hen)⟩) hleaves hs
  exact ⟨e, hz.sub e he, h⟩

/-- **The layers.** The last layer is empty iff `F` holds no fair component. -/
theorem forward_iff (k : M.Kept inst goal C T) (L : List σ) (hL : ∀ s, M.Reach s → s ∈ L)
    (hfs : ∀ f s, M.Reach s → M.Enabled inst f s → f ∈ fs)
    (hz : Shrunk M inst C T (M.From trig goal) Z)
    (hmet : ∀ f, f ∈ fs → ∀ s, Z s → M.metForth inst C T f Z s)
    (hmoved : ∀ s, Z s → moved C Z s) :
    (∃ s, Z s) ↔ ∃ e, M.From trig goal e ∧ M.FairComp inst goal e := by
  have hZ : ∀ s, Z s → M.Reach s ∧ ¬ goal s := fun s hs => (hz.sub s hs).reach
  refine ⟨fun ⟨s, hs⟩ => ?_, fun ⟨e, hF, h⟩ => ⟨e, hz.fair k hF h⟩⟩
  obtain ⟨e, he, h⟩ := fixed_forth k L hL hZ (fun f s hs => by
    by_cases hf : f ∈ fs
    · exact hmet f hf s hs
    · exact ⟨hs, s, hs, .refl s, .inl fun hen => hf (hfs f s (hZ s hs).1 hen)⟩) hmoved hs
  exact ⟨e, hz.sub e he, h⟩

/-- **N24, the verdict.** With `Z` the set either search ends at, the property holds under
`Fair_P` and the stop rule (D21) iff `F` holds no stop and `Z` is empty. -/
theorem liveHolds_iff_loop (L : List σ) (hL : ∀ s, M.Reach s → s ∈ L)
    (hz : (∃ s, Z s) ↔ ∃ e, M.From trig goal e ∧ M.FairComp inst goal e) :
    M.LiveHolds (fun ρ => M.FairP inst ρ ∧ StopsOnly stop ρ) trig goal ↔
      (∀ s, M.From trig goal s → ¬ M.IsStop inst stop goal s) ∧ ∀ s, ¬ Z s := by
  rw [liveHolds_iff_not_accepts L hL]
  constructor
  · refine fun hn => ⟨fun e ⟨s, hr, ht, hg, hp⟩ hs => hn ⟨s, e, hr, ht, hg, hp, .inl hs⟩,
      fun s hs => ?_⟩
    obtain ⟨e, ⟨s, hr, ht, hg, hp⟩, h⟩ := hz.1 ⟨s, hs⟩
    exact hn ⟨s, e, hr, ht, hg, hp, .inr h⟩
  · rintro ⟨hs, hZ⟩ ⟨s, e, hr, ht, hg, hp, h | h⟩
    · exact hs e ⟨s, hr, ht, hg, hp⟩ h
    · obtain ⟨x, hx⟩ := hz.2 ⟨e, ⟨s, hr, ht, hg, hp⟩, h⟩
      exact hZ x hx

end LTS

end RdraIsh
