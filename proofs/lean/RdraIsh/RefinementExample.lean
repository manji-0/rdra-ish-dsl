import RdraIsh.RefinementProj

/-!
# Examples of refinement (#683)

**The issue's protocol.** `H` has one variable, the order (`false` draft, `true` placed), and
one action `place`. `L` adds a request flag (`false` idle, `true` waiting) and two actions:
`send` (idle and draft to waiting) and `ack` (waiting to idle and placed). `send` maps to a
stutter and `ack` to `place`. `refines` discharges `refinesReach_proj` with the invariant
"waiting implies draft", and `variant` discharges `variant_of_actions` with the measure
"1 while idle, 0 while waiting". `placed_after_ack` reads an `after` assertion of `H` on `L`.

**`can_reach` does not transfer.** `lost_canReach` gives an `L` with no steps that refines an
`H` in which every reachable state can reach `true`; no state of `L` maps to `true`.
-/

namespace RdraIsh.Refinement.Example

open LTS Proj

/-- Variables of `L`: `false` is the order, `true` the request flag. -/
abbrev VL := Bool

def upd (s : VL → Bool) (x : VL) (y : Bool) : VL → Bool := fun z => if z = x then y else s z

inductive LA where
  | send
  | ack

inductive HA where
  | place

def Lsys : ActSys VL Bool LA where
  init s := s false = false ∧ s true = false
  guard
    | .send, s => s true = false ∧ s false = false
    | .ack, s => s true = true
  eff
    | .send, s => upd s true true
    | .ack, s => upd (upd s true false) false true

def Hsys : ActSys Unit Bool HA where
  init s := s () = false
  guard
    | .place, s => s () = false
  eff
    | .place, _ => fun _ => true

/-- `H`'s variable is `L`'s variable `false`. -/
def ι : Unit → VL := fun _ => false

def g : LA → Option HA
  | .send => none
  | .ack => some .place

/-- Waiting implies draft. -/
def Inv (s : VL → Bool) : Prop := s true = true → s false = false

theorem inv_init : ∀ s, Lsys.init s → Inv s := by
  intro s ⟨_, h2⟩ h
  rw [h2] at h
  cases h

theorem inv_step : ∀ s a, Inv s → Lsys.guard a s → Inv (Lsys.eff a s) := by
  intro s a _ hg
  cases a with
  | send => intro _; exact hg.2
  | ack => intro h; simp [Lsys, upd] at h

theorem refines : RefinesReach Lsys.lts Hsys.lts (proj ι) g := by
  refine refinesReach_proj (I := Inv) ?_ inv_init inv_step ?_
  · intro s ⟨h1, _⟩
    exact h1
  · intro a
    cases a with
    | send =>
      intro s _ _
      funext x
      simp [proj, ι, Lsys, upd]
    | ack =>
      intro s hI hg
      refine ⟨hI hg, ?_⟩
      funext x
      simp [proj, ι, Lsys, Hsys, upd]

def measure (s : VL → Bool) : Nat := if s true then 0 else 1

theorem variant : Variant Lsys.lts g measure := by
  refine variant_of_actions (I := Inv) inv_init inv_step ?_
  intro a ha s _ hg
  cases a with
  | send => simp [measure, Lsys, upd, hg.1]
  | ack => cases ha

/-- `after(place).assert(order = placed)` holds on `H`, so it holds of `L`'s `ack`. -/
theorem placed_after_ack :
    StepHolds Lsys.lts (fun s a t => g a = some .place → proj ι t ≠ proj ι s → t false = true) := by
  have hH : StepHolds Hsys.lts (fun s b t => b = .place → t ≠ s → t () = true) := by
    rintro s b t _ ⟨_, rfl⟩ _ _
    cases b
    rfl
  exact after_map refines hH

/-! ## A refinement that loses `can_reach` -/

def Lstuck : LTS Unit Unit where
  init _ := True
  step _ _ _ := False

def Hflip : LTS Bool Unit where
  init s := s = false
  step s _ t := s = false ∧ t = true

/-- `Lstuck` refines `Hflip`, every reachable state of `Hflip` can reach `true`, and no
reachable state of `Lstuck` can reach a state that maps to `true`. -/
theorem lost_canReach :
    Refines Lstuck Hflip (fun _ => false) (fun _ => none) ∧
      (∀ s, Hflip.Reach s → ∃ t, Hflip.PathWithin (fun _ => True) s t ∧ t = true) ∧
      ¬ (∀ s, Lstuck.Reach s →
          ∃ t, Lstuck.PathWithin (fun _ => True) s t ∧ (fun _ => false) t = true) := by
  refine ⟨⟨fun _ _ => rfl, fun _ _ _ h => h.elim⟩, ?_, ?_⟩
  · intro s _
    cases s with
    | false =>
      exact ⟨true, PathWithin.cons trivial ⟨(), rfl, rfl⟩ (PathWithin.refl trivial), rfl⟩
    | true => exact ⟨true, PathWithin.refl trivial, rfl⟩
  · intro h
    obtain ⟨_, _, h⟩ := h () (Reach.init trivial)
    cases h

end RdraIsh.Refinement.Example
