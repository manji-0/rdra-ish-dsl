import RdraIsh.Search

/-!
# A backward closure on a set of states (native.md, N6 to N8, on the symbolic engine's set)

`symbolic/deadlock.rs::into` grows a set backward inside `A` from `T`: it joins to the set the
states of `A` that step into it, one learned relation at a time, until nothing joins. This file
proves what it ends at, and that the readers of `can_reach` (`symbolic/reach.rs`) and of the
step and order forms (`symbolic/property.rs`) decide D22 and D19.

- **`grow_iff`**: when no state of `A` outside the set steps into it, the set holds exactly the
  states of `A` with a path inside `A` into `T`. The order the relations join in does not
  matter.
- **`LTS.canReach_iff`**: with `A` the reachable states that hold the bound rows and `T` those of
  them where the goal holds, `can_reach` holds iff every reachable triggered state is in the
  set.
- **`LTS.stable_iff`**, **`LTS.precedes_iff`**: the step forms are one pre-image, and
  `precedes` the same closure from the late states inside those not latched.

That `pre` returns the pre-image it names, and that the engine's set and relations are the
reachable states and the steps from them (`SymCert.eq_reach_of_least`,
`SymCert.step_iff_learned`), is not proved here.
-/

namespace RdraIsh

universe u v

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

end Grow

namespace LTS

variable {σ : Type u} {α : Type v} {M : LTS σ α}

/-- D22: from every reachable state where the trigger holds, some path that keeps the bound
rows present reaches the goal. -/
def CanReach (M : LTS σ α) (pres trig goal : σ → Prop) : Prop :=
  ∀ s, M.Reach s → trig s → ∃ t, Star (Within M.Next pres) s t ∧ pres t ∧ goal t

/-- The closure grown from the states of `goal` inside the reachable states of `pres` holds a
reachable state iff a path from it that stays in `pres` reaches the goal. -/
theorem canReach_from {pres goal X : σ → Prop}
    (h : Grow M.Next (fun s => M.Reach s ∧ pres s) (fun s => (M.Reach s ∧ pres s) ∧ goal s) X)
    (hstop : ∀ s t, M.Reach s ∧ pres s → M.Next s t → X t → X s) {s : σ} (hr : M.Reach s) :
    X s ↔ ∃ t, Star (Within M.Next pres) s t ∧ pres t ∧ goal t := by
  rw [grow_iff (fun _ hs => hs.1) h hstop s]
  constructor
  · rintro ⟨t, ⟨⟨hrt, hpt⟩, hg⟩, hp⟩
    refine ⟨t, ?_, hpt, hg⟩
    clear hrt hpt hg
    induction hp with
    | refl => exact .refl _
    | tail _ he ih => exact ih.tail ⟨he.1.2, he.2.1.2, he.2.2⟩
  · rintro ⟨t, hp, hpt, hg⟩
    have inside : M.Reach t ∧ Star (Within M.Next fun x => M.Reach x ∧ pres x) s t := by
      clear hpt hg
      induction hp with
      | refl => exact ⟨hr, .refl _⟩
      | tail _ he ih =>
        obtain ⟨a, ha⟩ := he.2.2
        have hr' := ih.1.step ha
        exact ⟨hr', ih.2.tail ⟨⟨ih.1, he.1⟩, ⟨hr', he.2.1⟩, a, ha⟩⟩
    exact ⟨t, ⟨⟨inside.1, hpt⟩, hg⟩, inside.2⟩

/-- **N8 on sets.** `can_reach` holds iff every reachable triggered state is in the set the loop
ends at, grown from the present states that meet the goal inside the reachable present ones. -/
theorem canReach_iff {pres trig goal X : σ → Prop}
    (h : Grow M.Next (fun s => M.Reach s ∧ pres s) (fun s => (M.Reach s ∧ pres s) ∧ goal s) X)
    (hstop : ∀ s t, M.Reach s ∧ pres s → M.Next s t → X t → X s) :
    M.CanReach pres trig goal ↔ ∀ s, M.Reach s → trig s → X s :=
  ⟨fun hc s hr ht => (canReach_from h hstop hr).2 (hc s hr ht),
    fun hx s hr ht => (canReach_from h hstop hr).1 (hx s hr ht)⟩

/-- D19, `stable(x)` and, per value of its column, `unchanged`: no step to another state leaves
a triggered state of `x` for one that holds the bound rows and not `x`. -/
def StableOn (M : LTS σ α) (pres trig x : σ → Prop) : Prop :=
  ∀ s t, M.Reach s → M.Next s t → t ≠ s → trig s → x s → pres t → x t

/-- **N6 on sets.** The step form holds iff no reachable triggered state of `x` is a predecessor
of a reachable state that holds the bound rows and not `x`. A step that stays where it is never
goes from one to the other, so the pre-image need not leave it out. -/
theorem stable_iff {pres trig x : σ → Prop} :
    M.StableOn pres trig x ↔
      ¬ ∃ s, (M.Reach s ∧ trig s ∧ x s) ∧ ∃ t, M.Next s t ∧ M.Reach t ∧ pres t ∧ ¬ x t := by
  constructor
  · rintro h ⟨s, ⟨hr, ht, hx⟩, t, hn, _, hp, hnx⟩
    exact hnx (h s t hr hn (fun he => hnx (he ▸ hx)) ht hx hp)
  · intro h s t hr hn _ ht hx hp
    refine Classical.byContradiction fun hnx => h ⟨s, ⟨hr, ht, hx⟩, t, hn, ?_, hp, hnx⟩
    obtain ⟨a, ha⟩ := hn
    exact hr.step ha

/-- N7's reading of D19: `precedes(x, y)` fails when a path from an initial state reaches a state
where the trigger and `y` hold through states, its own ends included, where the trigger and `x`
do not. `latched` is "the trigger and `x` hold", `late` "the trigger and `y` hold". -/
def Overtaken (M : LTS σ α) (latched late : σ → Prop) : Prop :=
  ∃ s t, M.init s ∧ ¬ latched s ∧ Star (Within M.Next fun u => ¬ latched u) s t ∧
    ¬ latched t ∧ late t

/-- **N7 on sets.** `precedes` fails iff an initial state is in the closure of the late states
grown inside the reachable states not latched. The rings `witness.rs::Search::find` makes are
that closure, one step at a time. -/
theorem precedes_iff {latched late X : σ → Prop}
    (h : Grow M.Next (fun s => M.Reach s ∧ ¬ latched s)
      (fun s => (M.Reach s ∧ ¬ latched s) ∧ late s) X)
    (hstop : ∀ s t, M.Reach s ∧ ¬ latched s → M.Next s t → X t → X s) :
    M.Overtaken latched late ↔ ∃ s, M.init s ∧ X s := by
  have hc := fun s => canReach_from (M := M) h hstop (s := s)
  constructor
  · rintro ⟨s, t, hi, _, hp, hl, hq⟩
    exact ⟨s, hi, (hc s (.init hi)).2 ⟨t, hp, hl, hq⟩⟩
  · rintro ⟨s, hi, hx⟩
    obtain ⟨t, hp, hl, hq⟩ := (hc s (.init hi)).1 hx
    have hs : ¬ latched s := by
      rcases hp.cases_head with rfl | ⟨u, he, _⟩
      · exact hl
      · exact he.1
    exact ⟨s, t, hi, hs, hp, hl, hq⟩

end LTS

end RdraIsh
