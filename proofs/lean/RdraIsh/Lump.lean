import RdraIsh.LTS

/-!
# Value classes of create-chosen columns (rule Q1)

`lifecycle/classes.rs` rewrites a safety cone that nothing else decides: each `Choose` of a
lumpable column keeps one value per class of values no atom tells apart.
This file proves that the rewritten system and the original are strongly bisimilar with the
same labels, and that the rewritten system is a sub-system of the original, so every
invariant read as (R) asks has the same verdict in both and every run of the rewritten system
is a run of the original. An `after` assertion also observes whether a step changes the state,
which bisimulation alone does not preserve. For those steps Rust excludes every written column
from lumping (A31, condition (S)); the argument is in docs/theory/cones.md, not proved here.

The model. A state gives each cell `c : γ` a value `ν`. A predicate reads cells through
literal atoms `atom c S` (`c = lit`, `c != lit`, `c in (lits)`, a number's order against a
literal: `S` is the set of values it holds for) and through any other relation of two cells
`rel c d R` (`c = d`, an order), under negation, conjunction and disjunction. A quantifier over the present slots of an entity
is a finite conjunction or disjunction of implications from the slots' existence cells, which
the lumping never touches, so these forms cover it. An action has a guard and, per cell, one
effect: keep the value, set a literal, choose among a set of values, copy what another cell holds
(`copy d`), or read the pre-state (`read f`, a transition, a sum, a link: any other write).

`Classes` names the lumpable cells (`lump`) and the atoms that read each (`atoms`): two values
of a cell are equivalent (`Equiv`) when every atom on it agrees on them. The side conditions of
classes.rs are `Reads` (R: a lumpable cell is read by its own atoms only, and never by `rel`)
and `Eff.Lumps` (W: a lumpable cell is never written by `read`; any other cell's `read` depends
only on cells outside the lumping; a copy joins two lumpable cells, the source read by each atom
of the target, or two others). The Rust copy is a choice of every value that a guard pins to the
source; that the choice always offers the source's value is read from the code. A delete's reset is a `set` of the base value. A `cut`
keeps, of each choice on a lumpable cell, a subset that meets every class the choice offers
(`Cut`); classes.rs keeps one value per class, base when offered.

Theorems: `atom_congr` and `eval_congr` (states related by `Rel` satisfy the same predicates),
`copy_rel` (a copy takes equivalent values to equivalent values),
`step_congr` (a step of the original is matched by a step of the cut system with the same
action, and the other way), `sub` (a step of the cut system is a step of the original),
`bisim` (`Rel` is a label-preserving strong bisimulation that relates each initial state to
itself), and `holds_iff` (an invariant read as (R) asks holds in one system exactly when it
holds in the other).
-/

namespace RdraIsh

namespace Lump

universe u v w

/-- A state predicate over cells `γ` holding values `ν`. -/
inductive Pred (γ : Type u) (ν : Type v) : Type (max u v) where
  | tt : Pred γ ν
  /-- A literal atom on one cell: it holds when the cell's value is in `S`. -/
  | atom (c : γ) (S : ν → Prop) : Pred γ ν
  /-- Any other read: a relation of two cells (`c = d`, an order, a copy). -/
  | rel (c d : γ) (R : ν → ν → Prop) : Pred γ ν
  | not (p : Pred γ ν) : Pred γ ν
  | and (p q : Pred γ ν) : Pred γ ν
  | or (p q : Pred γ ν) : Pred γ ν

variable {γ : Type u} {ν : Type v}

/-- The value of a predicate on a state. -/
def eval : Pred γ ν → (γ → ν) → Prop
  | .tt, _ => True
  | .atom c S, s => S (s c)
  | .rel c d R, s => R (s c) (s d)
  | .not p, s => ¬ eval p s
  | .and p q, s => eval p s ∧ eval q s
  | .or p q, s => eval p s ∨ eval q s

/-- The lumpable cells and the atoms that read each. -/
structure Classes (γ : Type u) (ν : Type v) where
  lump : γ → Prop
  atoms : γ → (ν → Prop) → Prop

namespace Classes

variable (K : Classes γ ν)

/-- Two values of cell `c` that every atom on `c` gives the same truth value. -/
def Equiv (c : γ) (x y : ν) : Prop := ∀ S, K.atoms c S → (S x ↔ S y)

theorem Equiv.refl (c : γ) (x : ν) : K.Equiv c x x := fun _ _ => Iff.rfl

theorem Equiv.symm {c : γ} {x y : ν} (h : K.Equiv c x y) : K.Equiv c y x :=
  fun S hS => (h S hS).symm

/-- Cell `c` holds `x` in one state and `y` in the other: equivalent values on a lumpable
cell, the same value on any other. -/
def CellRel (c : γ) (x y : ν) : Prop := (K.lump c → K.Equiv c x y) ∧ (¬ K.lump c → x = y)

/-- Two states that agree outside the lumpable cells and hold equivalent values in them. -/
def Rel (s t : γ → ν) : Prop := ∀ c, K.CellRel c (s c) (t c)

theorem CellRel.refl (c : γ) (x : ν) : K.CellRel c x x :=
  ⟨fun _ => Equiv.refl K c x, fun _ => rfl⟩

theorem Rel.refl (s : γ → ν) : K.Rel s s := fun c => CellRel.refl K c (s c)

/-- (R): a lumpable cell is read by its own atoms only, and by no other relation. -/
def Reads : Pred γ ν → Prop
  | .tt => True
  | .atom c S => K.lump c → K.atoms c S
  | .rel c d _ => ¬ K.lump c ∧ ¬ K.lump d
  | .not p => Reads p
  | .and p q => Reads p ∧ Reads q
  | .or p q => Reads p ∧ Reads q

end Classes

open Classes

variable {K : Classes γ ν}

/-- A literal atom on a cell the lumping keeps whole, or one of a lumpable cell's own atoms,
has the same value on related states. -/
theorem atom_congr {c : γ} {S : ν → Prop} {s t : γ → ν} (hR : K.Reads (.atom c S))
    (hr : K.Rel s t) : eval (.atom c S) s ↔ eval (.atom c S) t := by
  by_cases h : K.lump c
  · exact (hr c).1 h S (hR h)
  · show S (s c) ↔ S (t c)
    rw [(hr c).2 h]

/-- A predicate read as (R) asks has the same value on related states. -/
theorem eval_congr {s t : γ → ν} (hr : K.Rel s t) :
    ∀ p : Pred γ ν, K.Reads p → (eval p s ↔ eval p t)
  | .tt, _ => Iff.rfl
  | .atom _ _, hR => atom_congr hR hr
  | .rel c d R, hR => by
    show R (s c) (s d) ↔ R (t c) (t d)
    rw [(hr c).2 hR.1, (hr d).2 hR.2]
  | .not p, hR => not_congr (eval_congr hr p hR)
  | .and p q, hR => and_congr (eval_congr hr p hR.1) (eval_congr hr q hR.2)
  | .or p q, hR => or_congr (eval_congr hr p hR.1) (eval_congr hr q hR.2)

/-- One effect of an action on one cell. -/
inductive Eff (γ : Type u) (ν : Type v) : Type (max u v) where
  | keep : Eff γ ν
  /-- A literal assignment, or a delete's reset to base. -/
  | set (x : ν) : Eff γ ν
  /-- A choice among the values `vs` holds of. -/
  | choose (vs : ν → Prop) : Eff γ ν
  /-- The value another cell holds in the pre-state. -/
  | copy (d : γ) : Eff γ ν
  /-- Any other write: a value the pre-state decides. -/
  | read (f : (γ → ν) → ν → Prop) : Eff γ ν

namespace Eff

/-- `y` is a value the effect may leave in a cell that held `x` in the pre-state `s`. -/
def ok : Eff γ ν → (γ → ν) → ν → ν → Prop
  | .keep, _, x, y => y = x
  | .set z, _, _, y => y = z
  | .choose vs, _, _, y => vs y
  | .copy d, s, _, y => y = s d
  | .read f, s, _, y => f s y

/-- (W) for one cell: a lumpable cell is not written by `read`, another cell's `read`
depends only on what related states agree on, and a copy joins two cells that are both lumpable,
the source by every atom that reads the target, or neither. -/
def Lumps (K : Classes γ ν) (c : γ) : Eff γ ν → Prop
  | .copy d => (K.lump c ↔ K.lump d) ∧ ∀ S, K.atoms c S → K.atoms d S
  | .read f => ¬ K.lump c ∧ ∀ s t, K.Rel s t → ∀ y, (f s y ↔ f t y)
  | _ => True

/-- The effect with its choice on cell `c` cut by `cut`. -/
def cutAt (cut : γ → (ν → Prop) → ν → Prop) (c : γ) : Eff γ ν → Eff γ ν
  | .choose vs => .choose (cut c vs)
  | e => e

end Eff

/-- An action: a guard and one effect per cell. -/
structure Act (γ : Type u) (ν : Type v) where
  guard : Pred γ ν
  eff : γ → Eff γ ν

namespace Act

/-- A step of `a` from `s` to `s'`. -/
def step (a : Act γ ν) (s s' : γ → ν) : Prop :=
  eval a.guard s ∧ ∀ c, (a.eff c).ok s (s c) (s' c)

/-- (R) and (W) for an action. -/
def Lumps (K : Classes γ ν) (a : Act γ ν) : Prop :=
  K.Reads a.guard ∧ ∀ c, (a.eff c).Lumps K c

/-- The action with each choice cut. -/
def cut (cut : γ → (ν → Prop) → ν → Prop) (a : Act γ ν) : Act γ ν :=
  { guard := a.guard, eff := fun c => (a.eff c).cutAt cut c }

end Act

/-- What classes.rs keeps of a choice: of a lumpable cell's, a subset that meets every class
the choice offers; of any other cell's, the whole choice. -/
def Cut (K : Classes γ ν) (cut : γ → (ν → Prop) → ν → Prop) : Prop :=
  (∀ c vs y, cut c vs y → vs y) ∧
  (∀ c vs y, K.lump c → vs y → ∃ y', cut c vs y' ∧ K.Equiv c y y') ∧
  (∀ c vs y, ¬ K.lump c → vs y → cut c vs y)

variable {cut : γ → (ν → Prop) → ν → Prop}

/-- A copy takes related sources to related targets. -/
theorem copy_rel {c d : γ} (h : (Eff.copy d : Eff γ ν).Lumps K c) {x y : ν}
    (hr : K.CellRel d x y) : K.CellRel c x y :=
  ⟨fun hc S hS => hr.1 (h.1.1 hc) S (h.2 S hS), fun hn => hr.2 fun hd => hn (h.1.2 hd)⟩

/-- One cell of a step of the original, matched by the cut effect from a related state. -/
theorem cell_fwd (hK : Cut K cut) {c : γ} {e : Eff γ ν} (he : e.Lumps K c) {s t : γ → ν}
    (hr : K.Rel s t) {y : ν} (hy : e.ok s (s c) y) :
    ∃ y', (e.cutAt cut c).ok t (t c) y' ∧ K.CellRel c y y' := by
  cases e with
  | keep =>
    refine ⟨t c, rfl, ?_⟩
    have hy : y = s c := hy
    rw [hy]; exact hr c
  | set z =>
    have hy : y = z := hy
    exact ⟨z, rfl, hy ▸ CellRel.refl K c z⟩
  | choose vs =>
    have hy : vs y := hy
    by_cases h : K.lump c
    · obtain ⟨y', hc, heq⟩ := hK.2.1 c vs y h hy
      exact ⟨y', hc, fun _ => heq, fun hn => absurd h hn⟩
    · exact ⟨y, hK.2.2 c vs y h hy, CellRel.refl K c y⟩
  | copy d =>
    have hy : y = s d := hy
    exact ⟨t d, rfl, hy ▸ copy_rel he (hr d)⟩
  | read f =>
    have hy : f s y := hy
    exact ⟨y, (he.2 s t hr y).1 hy, CellRel.refl K c y⟩

/-- One cell of a step of the cut system, matched by the original effect from a related
state. -/
theorem cell_bwd (hK : Cut K cut) {c : γ} {e : Eff γ ν} (he : e.Lumps K c) {s t : γ → ν}
    (hr : K.Rel s t) {y' : ν} (hy : (e.cutAt cut c).ok t (t c) y') :
    ∃ y, e.ok s (s c) y ∧ K.CellRel c y y' := by
  cases e with
  | keep =>
    refine ⟨s c, rfl, ?_⟩
    have hy : y' = t c := hy
    rw [hy]; exact hr c
  | set z =>
    have hy : y' = z := hy
    exact ⟨z, rfl, hy ▸ CellRel.refl K c z⟩
  | choose vs =>
    have hy : cut c vs y' := hy
    exact ⟨y', hK.1 c vs y' hy, CellRel.refl K c y'⟩
  | copy d =>
    have hy : y' = t d := hy
    exact ⟨s d, rfl, hy ▸ copy_rel he (hr d)⟩
  | read f =>
    have hy : f t y' := hy
    exact ⟨y', (he.2 s t hr y').2 hy, CellRel.refl K c y'⟩

/-- A step of the original from `s` is matched, with the same action, by a step of the cut
system from any state related to `s`, and the other way, to related successors. -/
theorem step_congr (hK : Cut K cut) {a : Act γ ν} (ha : a.Lumps K) {s t : γ → ν}
    (hr : K.Rel s t) :
    (∀ s', a.step s s' → ∃ t', (a.cut cut).step t t' ∧ K.Rel s' t') ∧
    (∀ t', (a.cut cut).step t t' → ∃ s', a.step s s' ∧ K.Rel s' t') := by
  constructor
  · intro s' ⟨hg, hs⟩
    have each := fun c => cell_fwd hK (ha.2 c) hr (hs c)
    refine ⟨fun c => Classical.choose (each c), ⟨(eval_congr hr _ ha.1).1 hg, ?_⟩, ?_⟩
    · exact fun c => (Classical.choose_spec (each c)).1
    · exact fun c => (Classical.choose_spec (each c)).2
  · intro t' ⟨hg, ht⟩
    have each := fun c => cell_bwd hK (ha.2 c) hr (ht c)
    refine ⟨fun c => Classical.choose (each c), ⟨(eval_congr hr _ ha.1).2 hg, ?_⟩, ?_⟩
    · exact fun c => (Classical.choose_spec (each c)).1
    · exact fun c => (Classical.choose_spec (each c)).2

/-- A step of the cut system is a step of the original: the cut keeps a subset of each
choice and changes nothing else. -/
theorem sub (hK : Cut K cut) {a : Act γ ν} {t t' : γ → ν} (h : (a.cut cut).step t t') :
    a.step t t' := by
  refine ⟨h.1, fun c => ?_⟩
  have hc := h.2 c
  show (a.eff c).ok t (t c) (t' c)
  revert hc
  show ((a.eff c).cutAt cut c).ok t (t c) (t' c) → (a.eff c).ok t (t c) (t' c)
  cases a.eff c with
  | choose vs => exact hK.1 c vs (t' c)
  | keep => exact id
  | set _ => exact id
  | copy _ => exact id
  | read _ => exact id

variable {α : Type w}

/-- The system of actions `acts`, labelled by action, from the initial states `I`. -/
def sys (I : (γ → ν) → Prop) (acts : α → Act γ ν) : LTS (γ → ν) α :=
  { init := I, step := fun s i s' => (acts i).step s s' }

/-- The same system with each choice cut. -/
def cutSys (I : (γ → ν) → Prop) (acts : α → Act γ ν) (cut : γ → (ν → Prop) → ν → Prop) :
    LTS (γ → ν) α :=
  sys I (fun i => (acts i).cut cut)

/-- `Rel` is a strong bisimulation between the original and the cut system that keeps each
step's action, and it relates each initial state to itself. -/
theorem bisim (hK : Cut K cut) {I : (γ → ν) → Prop} {acts : α → Act γ ν}
    (ha : ∀ i, (acts i).Lumps K) :
    (∀ s, I s → K.Rel s s) ∧
    (∀ s t i s', K.Rel s t → (sys I acts).step s i s' →
      ∃ t', (cutSys I acts cut).step t i t' ∧ K.Rel s' t') ∧
    (∀ s t i t', K.Rel s t → (cutSys I acts cut).step t i t' →
      ∃ s', (sys I acts).step s i s' ∧ K.Rel s' t') :=
  ⟨fun s _ => Rel.refl K s,
   fun _ _ i s' hr hs => (step_congr hK (ha i) hr).1 s' hs,
   fun _ _ i t' hr ht => (step_congr hK (ha i) hr).2 t' ht⟩

/-- Every state the cut system reaches, the original reaches. -/
theorem reach_sub (hK : Cut K cut) {I : (γ → ν) → Prop} {acts : α → Act γ ν} {t : γ → ν}
    (h : (cutSys I acts cut).Reach t) : (sys I acts).Reach t := by
  induction h with
  | init hi => exact LTS.Reach.init hi
  | step _ hs ih => exact LTS.Reach.step ih (sub hK hs)

/-- Every state the original reaches is related to one the cut system reaches. -/
theorem reach_rel (hK : Cut K cut) {I : (γ → ν) → Prop} {acts : α → Act γ ν}
    (ha : ∀ i, (acts i).Lumps K) {s : γ → ν} (h : (sys I acts).Reach s) :
    ∃ t, (cutSys I acts cut).Reach t ∧ K.Rel s t := by
  induction h with
  | init hi => exact ⟨_, LTS.Reach.init hi, Rel.refl K _⟩
  | step _ hs ih =>
    obtain ⟨t, ht, hr⟩ := ih
    obtain ⟨t', ht', hr'⟩ := (step_congr hK (ha _) hr).1 _ hs
    exact ⟨t', LTS.Reach.step ht ht', hr'⟩

/-- An invariant read as (R) asks holds on the original exactly when it holds on the cut
system: the verdict of every rule of a cone is the verdict of the cone with value classes. -/
theorem holds_iff (hK : Cut K cut) {I : (γ → ν) → Prop} {acts : α → Act γ ν}
    (ha : ∀ i, (acts i).Lumps K) {p : Pred γ ν} (hp : K.Reads p) :
    (sys I acts).Holds (eval p) ↔ (cutSys I acts cut).Holds (eval p) := by
  constructor
  · intro h t ht
    exact h t (reach_sub hK ht)
  · intro h s hs
    obtain ⟨t, ht, hr⟩ := reach_rel hK ha hs
    exact (eval_congr hr p hp).2 (h t ht)

end Lump

end RdraIsh
