import RdraIsh.SymRefine

/-!
# The ways a guard holds: witnesses and disjuncts (docs/design/symbolic-engine.md)

The symbolic engine splits a group per binding further, into one group per way the action's
guards can hold there (`symbolic/lift.rs`, `learn::Kind::Lifted`): a disjunct of each `Or`
(rule L3) and a witness slot of each `Exists` whose body reads no successor (rule L2), reached
from a guard's root through `And`, `Or` and `Exists` only. Each way's moves keep the label of
the action and the binding. This file gives, on the slot model of `SymActions.lean`:

- the evaluation lemmas the rules rest on: an `any` holds when its body holds at some present
  slot (`Pred.unbind_eval`), an `or` when one side does and an `and` when both do
  (`Split.eval_iff`, `Split.and_iff`), and an action whose guard is one `or` steps by one
  disjunct or the other (`Lift.Split.step_iff`);
- for any family of ways whose disjunction is the guards at a binding, the steps of the ways
  are the system's steps with that label (`Lift.step_iff`), so the family's relation is the
  system's (`Lift.next_eq`) and reaches what it reaches (`Lift.reach_eq`), and a reader of
  the steps labelled `(a, b)` reads the same steps from the ways (`Lift.reader_label`).

That `lift.rs::shapes` builds such a family from the evaluation lemmas is not modelled. A
debug or `shadow` build holds each way's moves among the binding's (`each_lifted_move`); a
`shadow` build compares the set learned with ways to the set learned with one group per
action (`symbolic_groups`) when a group split, which `RDRA_ISH_FORCE_SPLIT` forces.
-/

namespace RdraIsh.SymAct

open LTS
open Act (Role Param Binding Rows)

variable {K E C O A : Type}

namespace Sys

variable (S : Sys K E C O A)

/-- **`Pred.unbind_eval`**: an `any` holds when its body holds with some present slot of
its entity as the innermost binder: its witness. -/
theorem Pred.unbind_eval (s t : St E C O) (b : Nat → Nat) (env : List Nat) (e : E)
    (p : Pred E C O) :
    S.eval s t b env (.any e p) = true ↔
      ∃ k, k < S.n (S.cls e) ∧ isPresent s e k = true ∧ S.eval s t b (k :: env) p = true := by
  simp only [eval, List.any_eq_true, List.mem_range, Bool.and_eq_true]

/-- **`Split.eval_iff`**: an `or` holds when one of its disjuncts does. -/
theorem Split.eval_iff (s t : St E C O) (b : Nat → Nat) (env : List Nat) (p q : Pred E C O) :
    S.eval s t b env (.or p q) = true ↔
      S.eval s t b env p = true ∨ S.eval s t b env q = true := by
  simp [eval]

/-- **`Split.and_iff`**: an `and` holds when both its parts do. -/
theorem Split.and_iff (s t : St E C O) (b : Nat → Nat) (env : List Nat) (p q : Pred E C O) :
    S.eval s t b env (.and p q) = true ↔
      S.eval s t b env p = true ∧ S.eval s t b env q = true := by
  simp [eval]

end Sys

namespace Lift

variable (S : Sys K E C O A) [DecidableEq E] [DecidableEq C] [DecidableEq O]

/-- The ways of the guards of action `a` at a binding, indexed by `ι`: `holds a b i s t`
says the guards hold way `i` from `s` with successor `t`. They are the guards' ways when,
on every pair of states, the guards hold just when some way does. -/
def Ways {ι : Type} (holds : A → Binding → ι → St E C O → St E C O → Prop) : Prop :=
  ∀ a b s t, (∀ φ ∈ S.guards a, S.eval s t b.slot [] φ = true) ↔ ∃ i, holds a b i s t

/-- A step of one way: the system's step with the way in place of the guards. -/
def wayStep {ι : Type} (holds : A → Binding → ι → St E C O → St E C O → Prop) (a : A)
    (b : Binding) (i : ι) (s t : St E C O) : Prop :=
  S.BindOk (S.params a) b.slot s ∧ S.PicksOk (S.effs a) s b ∧ holds a b i s t ∧
    t = S.post a b s

/-- **`Lift.step_iff`**: a step labelled `(a, b)` is a step of one of its ways. -/
theorem step_iff {ι : Type} {holds : A → Binding → ι → St E C O → St E C O → Prop}
    (hw : Ways S holds) (a : A) (b : Binding) (s t : St E C O) :
    S.lts.step s (a, b) t ↔ ∃ i, wayStep S holds a b i s t := by
  constructor
  · rintro ⟨hb, hp, hg, ht⟩
    obtain ⟨i, hi⟩ := (hw a b s t).1 hg
    exact ⟨i, hb, hp, hi, ht⟩
  · rintro ⟨i, hb, hp, hi, ht⟩
    exact ⟨hb, hp, (hw a b s t).2 ⟨i, hi⟩, ht⟩

/-- The system the engine learns with every binding split into its ways: one group per
action, binding and way, each step labelled with the action and the binding. -/
def lifted {ι : Type} (holds : A → Binding → ι → St E C O → St E C O → Prop) :
    LTS (St E C O) (A × Binding × ι) where
  init := S.Init
  step s g t := wayStep S holds g.1 g.2.1 g.2.2 s t

/-- **`Lift.reader_label`**: the steps of the ways that carry the label `(a, b)` are the
system's steps with that label, so a reader of labelled steps reads the same steps. -/
theorem reader_label {ι : Type} {holds : A → Binding → ι → St E C O → St E C O → Prop}
    (hw : Ways S holds) (a : A) (b : Binding) (s t : St E C O) :
    (∃ i, (lifted S holds).step s (a, b, i) t) ↔ S.lts.step s (a, b) t :=
  (step_iff S hw a b s t).symm

/-- **`Lift.next_eq`**: the ways' steps are the cone system's. -/
theorem next_eq {ι : Type} {holds : A → Binding → ι → St E C O → St E C O → Prop}
    (hw : Ways S holds) (s t : St E C O) :
    (lifted S holds).Next s t ↔ S.lts.Next s t := by
  constructor
  · rintro ⟨⟨a, b, i⟩, h⟩
    exact ⟨(a, b), (reader_label S hw a b s t).1 ⟨i, h⟩⟩
  · rintro ⟨⟨a, b⟩, h⟩
    obtain ⟨i, hi⟩ := (reader_label S hw a b s t).2 h
    exact ⟨(a, b, i), hi⟩

/-- **`Lift.reach_eq`**: the ways reach what the cone system reaches. -/
theorem reach_eq {ι : Type} {holds : A → Binding → ι → St E C O → St E C O → Prop}
    (hw : Ways S holds) (s : St E C O) :
    (lifted S holds).Reach s ↔ S.lts.Reach s := by
  constructor
  · intro h
    induction h with
    | init hi => exact Reach.init hi
    | @step u l v _ hst ih =>
      obtain ⟨_, hb⟩ := (next_eq S hw u v).1 ⟨l, hst⟩
      exact Reach.step ih hb
  · intro h
    induction h with
    | init hi => exact Reach.init hi
    | @step u l v _ hst ih =>
      obtain ⟨_, hb⟩ := (next_eq S hw u v).2 ⟨l, hst⟩
      exact Reach.step ih hb

/-- **`Split.step_iff`**: rule L3 on one guard: when the guards of `a` are one `or`, a step
labelled `(a, b)` is a step of the left disjunct or of the right one. -/
theorem Split.step_iff (a : A) (b : Binding) (p q : Pred E C O) (hg : S.guards a = [.or p q])
    (s t : St E C O) :
    S.lts.step s (a, b) t ↔
      (S.BindOk (S.params a) b.slot s ∧ S.PicksOk (S.effs a) s b ∧
          S.eval s t b.slot [] p = true ∧ t = S.post a b s) ∨
        (S.BindOk (S.params a) b.slot s ∧ S.PicksOk (S.effs a) s b ∧
          S.eval s t b.slot [] q = true ∧ t = S.post a b s) := by
  simp only [Sys.lts, hg, List.mem_singleton, forall_eq, Sys.Split.eval_iff]
  constructor
  · rintro ⟨h1, h2, h3 | h3, h4⟩
    · exact .inl ⟨h1, h2, h3, h4⟩
    · exact .inr ⟨h1, h2, h3, h4⟩
  · rintro (⟨h1, h2, h3, h4⟩ | ⟨h1, h2, h3, h4⟩)
    · exact ⟨h1, h2, .inl h3, h4⟩
    · exact ⟨h1, h2, .inr h3, h4⟩

end Lift

end RdraIsh.SymAct
