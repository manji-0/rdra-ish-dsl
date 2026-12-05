import RdraIsh.RefinementOverlay

/-!
# An overlay that checks at the wrong step, and one that checks at the commit

docs/theory/refinement.md, "The overlay instance". `H` has two variables, the session (`false`:
out, `true`: signed in) and the post (`false`: draft, `true`: published), and three actions:
`signIn`, `signOut`, and `publish`, which needs the session. `L` adds one delta variable, the
request flag (`false`: idle, `true`: sent), and four actions: `signIn` and `signOut` inherited,
`send` a stutter that sets the flag, and `handle` a commit of `publish`.

`Lbad` checks the session in `send` and not in `handle`. The session can end between the two
(`signIn`, `send`, `signOut`, `handle`), so `handle` is enabled where `publish` is not, and
`Lbad` does not refine `H` (`toctou_not_refines`), though each of its actions meets its role
and the commit's effect is `publish`'s. `Lgood` checks the session in `handle`, so its commit
obligation holds on every state and `refines_overlay` gives `good_refines`.
-/

namespace RdraIsh.Refinement.OverlayExample

open LTS Proj Overlay

/-- `H`'s variables: `false` the session, `true` the post. -/
abbrev VH := Bool

/-- The variables of `L`: those of `H`, and the request flag `inr ()`. -/
abbrev VL := VH ⊕ Unit

def upd (s : VL → Bool) (x : VL) (y : Bool) : VL → Bool := fun z => if z = x then y else s z

inductive LA where
  | signIn
  | signOut
  | send
  | handle

inductive HA where
  | signIn
  | signOut
  | publish

def Hsys : ActSys VH Bool HA where
  init s := s false = false ∧ s true = false
  guard
    | .signIn, s => s false = false
    | .signOut, s => s false = true
    | .publish, s => s false = true
  eff
    | .signIn, s => fun x => if x = false then true else s x
    | .signOut, s => fun x => if x = false then false else s x
    | .publish, s => fun x => if x = true then true else s x

/-- `L` with `send` checking the session and `handle` checking only the request. -/
def Lbad : ActSys VL Bool LA where
  init s := s (.inl false) = false ∧ s (.inl true) = false ∧ s (.inr ()) = false
  guard
    | .signIn, s => s (.inl false) = false
    | .signOut, s => s (.inl false) = true
    | .send, s => s (.inl false) = true ∧ s (.inr ()) = false
    | .handle, s => s (.inr ()) = true
  eff
    | .signIn, s => upd s (.inl false) true
    | .signOut, s => upd s (.inl false) false
    | .send, s => upd s (.inr ()) true
    | .handle, s => upd (upd s (.inl true) true) (.inr ()) false

/-- `L` with the session checked again in `handle`. -/
def Lgood : ActSys VL Bool LA :=
  { Lbad with
    guard := fun
      | .handle, s => s (.inr ()) = true ∧ s (.inl false) = true
      | a, s => Lbad.guard a s }

def role : LA → Role HA
  | .signIn => .inherited .signIn
  | .signOut => .inherited .signOut
  | .send => .stutter
  | .handle => .commit .publish

/-- The write set: `send` writes the request flag, `handle` the post and the flag. -/
def wr : LA → VL → Prop
  | .signIn, x => x = .inl false
  | .signOut, x => x = .inl false
  | .send, x => x = .inr ()
  | .handle, x => x = .inl true ∨ x = .inr ()

theorem frame_bad : Frame Lbad wr := by
  intro a s x hx
  cases a <;> simp_all [Lbad, wr, upd]

theorem frame_good : Frame Lgood wr := by
  intro a s x hx
  cases a <;> simp_all [Lgood, Lbad, wr, upd]

theorem roleOk_bad : ∀ a, RoleOk Lbad Hsys wr a (role a) := by
  intro a
  cases a with
  | signIn =>
    refine ⟨fun s hg => hg, fun s => ?_⟩
    funext x
    cases x <;> simp [proj, Lbad, Hsys, upd]
  | signOut =>
    refine ⟨fun s hg => hg, fun s => ?_⟩
    funext x
    cases x <;> simp [proj, Lbad, Hsys, upd]
  | send => intro x; simp [wr]
  | handle =>
    intro s
    funext x
    cases x <;> simp [proj, Lbad, Hsys, upd]

theorem roleOk_good : ∀ a, RoleOk Lgood Hsys wr a (role a) := by
  intro a
  cases a with
  | signIn =>
    refine ⟨fun s hg => hg, fun s => ?_⟩
    funext x
    cases x <;> simp [proj, Lgood, Lbad, Hsys, upd]
  | signOut =>
    refine ⟨fun s hg => hg, fun s => ?_⟩
    funext x
    cases x <;> simp [proj, Lgood, Lbad, Hsys, upd]
  | send => intro x; simp [wr]
  | handle =>
    intro s
    funext x
    cases x <;> simp [proj, Lgood, Lbad, Hsys, upd]

theorem init_proj : ∀ s, Lbad.init s → Hsys.init (proj Sum.inl s) := by
  intro s ⟨h1, h2, _⟩
  exact ⟨h1, h2⟩

/-- **The check at the commit.** `Lgood` refines `H` on every state, by the overlay theorem and
the one condition on `handle`. -/
theorem good_refines :
    Refines Lgood.lts Hsys.lts (proj Sum.inl) (fun a => (role a).target) := by
  refine refines_overlay frame_good roleOk_good init_proj ?_
  intro a u hr s hg
  cases a <;> simp [role] at hr
  subst hr
  exact hg.2

/-- **The check at the send.** `Lbad` has a reachable state where `handle` is enabled and
`publish` is not: the session ended after the send. -/
theorem toctou_not_refines :
    ¬ RefinesReach Lbad.lts Hsys.lts (proj Sum.inl) (fun a => (role a).target) := by
  intro h
  let s0 : VL → Bool := fun _ => false
  let s1 := Lbad.eff .signIn s0
  let s2 := Lbad.eff .send s1
  let s3 := Lbad.eff .signOut s2
  have r0 : Lbad.lts.Reach s0 := Reach.init ⟨rfl, rfl, rfl⟩
  have r1 : Lbad.lts.Reach s1 := Reach.step (a := LA.signIn) r0 ⟨by simp [s0, Lbad], rfl⟩
  have r2 : Lbad.lts.Reach s2 := Reach.step (a := LA.send) r1 ⟨by simp [s1, s0, Lbad, upd], rfl⟩
  have r3 : Lbad.lts.Reach s3 := Reach.step (a := LA.signOut) r2 ⟨by simp [s2, s1, s0, Lbad, upd], rfl⟩
  have := commit_guard_of_refinesReach (a := .handle) (u := .publish) h rfl r3
    (by simp [s3, s2, s1, s0, Lbad, upd])
  simp [proj, Hsys, s3, s2, s1, s0, Lbad, upd] at this

end RdraIsh.Refinement.OverlayExample
