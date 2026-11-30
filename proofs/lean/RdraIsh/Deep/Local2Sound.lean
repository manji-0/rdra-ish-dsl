import RdraIsh.Deep.Local1Init
import RdraIsh.Deep.Local2
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₂ₐ` is sound

docs/design/lean-deep-compile.md, "Core₂". A model of `Core₂ₐ` with its parent reads left out
(`M2`) and its built system with the parent-read guards left out (`T2`) pass the check of
`Core₁` (`check1_of_check2`), whose proof gives their steps. A parent read and its built guard
read only the pre-state, and read it alike (`parent_read_eval`); so the steps of `M` and `T` are
those of `M2` and `T2` where the parent reads hold.
-/

namespace RdraIsh.Deep

/-- The model with its actions' parent reads left out. -/
def M2 (M : Model) : Model := { M with acts := M.acts.map paramAct }

/-- A built action with its parent-read guards left out. -/
def dropPR (b : Action) : Action :=
  { b with guards := b.guards.filter fun g => (isParentRead g).isNone }

/-- The built system with its parent-read guards left out. -/
def T2 (T : TS) : TS := { T with acts := T.acts.map dropPR }

variable {M : Model} {T : TS} {β : Bounds}

theorem actOk_M2 (m : Nat) (a : Act) (b : Action) :
    actOk (M2 M) T m a b = actOk M T m a b := rfl

theorem keyOk_M2 (a : Act) (e : Ent) (bi : Nat) (b : Action) :
    keyOk (M2 M) T a e bi b = keyOk M T a e bi b := rfl

theorem enc1_M2 (s : State) : enc1 (M2 M) T s = enc1 M T s := rfl

theorem Inv1_M2 (m : Nat) (s : State) : Inv1 (M2 M) T m s = Inv1 M T m s := rfl

theorem varsOk1_M2 : varsOk1 (M2 M) T = varsOk1 M T := rfl

end RdraIsh.Deep
