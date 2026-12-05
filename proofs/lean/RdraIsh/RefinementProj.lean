import RdraIsh.Refinement

/-!
# Refinement by a projection of variables (#683, the first form)

docs/theory/refinement.md, "The projection instance". Both systems are given by their actions
over valuations, in the style of `Actions.lean` but self-contained: a state is a valuation
`V → Val`, an action `a` is enabled where `guard a` holds and moves to `eff a s`. A
nondeterministic choice or a binding of parameters is part of the label, so `eff` is a
function.

`H`'s variables name some of `L`'s through `ι`, and the state map `proj ι` drops the others.
Then the step condition of `Refinement.Refines` splits per action into two conditions on the
states of an invariant `I` (`ActOk`):

- (a) an action `a` mapped to `b`: the guard of `a` implies the guard of `b` on the
  projection, and the effect of `a` on `H`'s variables is the effect of `b`;
- (b) an action mapped to a stutter writes no variable of `H`.

`refinesReach_proj` proves that (a) and (b) for every action, with `I` inductive, give
`RefinesReach`. `silent_of_frame` reduces (b) to the write set of the action, and
`variant_of_actions` the variant to a per-action condition.
-/

namespace RdraIsh.Refinement.Proj

open LTS

universe u v w

/-- A system by its actions over valuations `V → Val`. -/
structure ActSys (V : Type u) (Val : Type v) (A : Type w) where
  init : (V → Val) → Prop
  guard : A → (V → Val) → Prop
  eff : A → (V → Val) → (V → Val)

variable {V : Type u} {Val : Type v} {A : Type w}

/-- The transition system of an `ActSys`. -/
def ActSys.lts (S : ActSys V Val A) : LTS (V → Val) A where
  init := S.init
  step s a t := S.guard a s ∧ t = S.eff a s

/-- The projection of a valuation of `L`'s variables onto `H`'s, named in `L` by `ι`. -/
def proj {VL : Type u} {VH : Type w} (ι : VH → VL) (s : VL → Val) : VH → Val :=
  fun x => s (ι x)

section Proj

variable {VL : Type u} {VH : Type w} {AL : Type u} {AH : Type v}
variable {L : ActSys VL Val AL} {H : ActSys VH Val AH} {ι : VH → VL} {g : AL → Option AH}

/-- The per-action conditions on the states where `I` holds: (a) for a mapped action, (b) for
a stutter. -/
def ActOk (L : ActSys VL Val AL) (H : ActSys VH Val AH) (ι : VH → VL) (g : AL → Option AH)
    (I : (VL → Val) → Prop) (a : AL) : Prop :=
  match g a with
  | some b => ∀ s, I s → L.guard a s →
      H.guard b (proj ι s) ∧ proj ι (L.eff a s) = H.eff b (proj ι s)
  | none => ∀ s, I s → L.guard a s → proj ι (L.eff a s) = proj ι s

theorem stepOpt_of_actOk {I : (VL → Val) → Prop} {a : AL} (hok : ActOk L H ι g I a)
    {s : VL → Val} (hI : I s) (hg : L.guard a s) :
    StepOpt H.lts (proj ι s) (g a) (proj ι (L.eff a s)) := by
  unfold ActOk at hok
  cases hga : g a with
  | none =>
    rw [hga] at hok
    exact hok s hI hg
  | some b =>
    rw [hga] at hok
    obtain ⟨h1, h2⟩ := hok s hI hg
    exact ⟨h1, h2⟩

/-- **The projection instance of the local check.** If `L`'s initial states project into
`H`'s, `I` is an inductive invariant of `L`, and (a) and (b) hold for every action of `L` on
the states of `I`, then `L` refines `H` under the projection on its reachable states. -/
theorem refinesReach_proj {I : (VL → Val) → Prop}
    (hinit : ∀ s, L.init s → H.init (proj ι s))
    (hI0 : ∀ s, L.init s → I s) (hI : ∀ s a, I s → L.guard a s → I (L.eff a s))
    (hok : ∀ a, ActOk L H ι g I a) :
    RefinesReach L.lts H.lts (proj ι) g := by
  refine refinesReach_of_inv (I := I) hinit hI0 ?_ ?_
  · rintro s a t hs ⟨hg, rfl⟩
    exact hI s a hs hg
  · rintro s a t hs ⟨hg, rfl⟩
    exact stepOpt_of_actOk (hok a) hs hg

/-- **R2 through the projection instance.** With the conditions of `refinesReach_proj`, a state
predicate of `H` that holds on its reachable states holds, read through the projection, on
those of `L`. -/
theorem holds_proj {I : (VL → Val) → Prop}
    (hinit : ∀ s, L.init s → H.init (proj ι s))
    (hI0 : ∀ s, L.init s → I s) (hI : ∀ s a, I s → L.guard a s → I (L.eff a s))
    (hok : ∀ a, ActOk L H ι g I a) {P : (VH → Val) → Prop} (hP : H.lts.Holds P) :
    L.lts.Holds (fun s => P (proj ι s)) :=
  holds_map (refinesReach_proj hinit hI0 hI hok) hP

/-- With `I` everywhere true, (a) and (b) give `Refines` on every state. -/
theorem refines_proj (hinit : ∀ s, L.init s → H.init (proj ι s))
    (hok : ∀ a, ActOk L H ι g (fun _ => True) a) : Refines L.lts H.lts (proj ι) g := by
  refine ⟨hinit, ?_⟩
  rintro s a t ⟨hg, rfl⟩
  exact stepOpt_of_actOk (hok a) trivial hg

/-- Action `a` writes only the variables in `wr a`: its effect keeps every other one. -/
def Frame (L : ActSys VL Val AL) (wr : AL → VL → Prop) : Prop :=
  ∀ a s x, ¬ wr a x → L.eff a s x = s x

/-- **(b) from the write set.** An action whose write set holds no variable of `H` satisfies
(b) on every state. -/
theorem silent_of_frame {wr : AL → VL → Prop} (hF : Frame L wr) {a : AL}
    (hw : ∀ x, ¬ wr a (ι x)) (s : VL → Val) : proj ι (L.eff a s) = proj ι s :=
  funext fun x => hF a s (ι x) (hw x)

/-- **The variant per action.** If every action mapped to a stutter lowers `v` on the states
of an inductive invariant `I` where it is enabled, `v` is a variant of `L`. -/
theorem variant_of_actions {I : (VL → Val) → Prop} {v : (VL → Val) → Nat}
    (hI0 : ∀ s, L.init s → I s) (hI : ∀ s a, I s → L.guard a s → I (L.eff a s))
    (hdec : ∀ a, g a = none → ∀ s, I s → L.guard a s → v (L.eff a s) < v s) :
    Variant L.lts g v := by
  have hreach : ∀ s, L.lts.Reach s → I s := by
    intro s hs
    induction hs with
    | init h0 => exact hI0 _ h0
    | step _ hst ih =>
      obtain ⟨hg, rfl⟩ := hst
      exact hI _ _ ih hg
  rintro s a t hs ⟨hg, rfl⟩ hn
  exact hdec a hn s (hreach s hs) hg

end Proj

/-- **Every bound, by projection.** Families of action systems indexed by a bound `b`, whose
variables (one per row and column) depend on `b`: when the conditions of
`refinesReach_proj` hold at every bound for an invariant `I b`, which is what `rdra-ish refines`
proves for any number of rows with z3 (the encoding's states hold any number of rows), and a
state predicate of `H` holds at every bound, which is what `verify`'s proof gives a rule of
`H`, the predicate holds, read through the projection, on the reachable states of `L` at every
bound. -/
theorem holds_proj_family {B : Type} {VL : B → Type u} {VH : B → Type w} {AL : Type u}
    {AH : Type v} {L : ∀ b, ActSys (VL b) Val AL} {H : ∀ b, ActSys (VH b) Val AH}
    {ι : ∀ b, VH b → VL b} {g : AL → Option AH} {I : ∀ b, (VL b → Val) → Prop}
    (hinit : ∀ b s, (L b).init s → (H b).init (proj (ι b) s))
    (hI0 : ∀ b s, (L b).init s → I b s)
    (hI : ∀ b s a, I b s → (L b).guard a s → I b ((L b).eff a s))
    (hok : ∀ b a, ActOk (L b) (H b) (ι b) g (I b) a)
    {P : ∀ b, (VH b → Val) → Prop} (hP : ∀ b, (H b).lts.Holds (P b)) :
    ∀ b, (L b).lts.Holds (fun s => P b (proj (ι b) s)) :=
  fun b => holds_proj (hinit b) (hI0 b) (hI b) (hok b) (hP b)

end RdraIsh.Refinement.Proj
