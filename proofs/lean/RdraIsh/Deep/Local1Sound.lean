import RdraIsh.Deep.LocalInit
import RdraIsh.Deep.Local1
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₁` is sound

docs/design/lean-deep-compile.md, "Core₁". The proof reuses `Core₀`'s for the row part of each
action and adds the key parts: owners kept or bound, and the delete guard of D9.
-/

namespace RdraIsh.Deep

/-! ## A step's row reads its values, not its owners -/

theorem Expr.eval_vals {x y : Row} (h : x.vals = y.vals) : ∀ φ : Expr, φ.eval x = φ.eval y
  | .atom a => by simp [Expr.eval, Atom.eval, Row.get, h]
  | .not φ => by simp [Expr.eval, Expr.eval_vals h φ]
  | .and φ ψ => by simp [Expr.eval, Expr.eval_vals h φ, Expr.eval_vals h ψ]
  | .or φ ψ => by simp [Expr.eval, Expr.eval_vals h φ, Expr.eval_vals h ψ]
  | .tt => rfl

theorem rowHolds_vals {x y : Row} (h : x.vals = y.vals) (g : Guard) :
    rowHolds x g = rowHolds y g := by
  simp only [rowHolds]
  congr 1
  funext rd
  exact Expr.eval_vals h rd.body

/-- `rowHolds` by the row's existence and values. -/
def rh (ex : Ex) (vals : List Val) (g : Guard) : Bool := rowHolds { ex, vals } g

theorem rowHolds_eq_rh (r : Row) (g : Guard) : rowHolds r g = rh r.ex r.vals g :=
  by unfold rh; exact rowHolds_vals (x := r) (y := { ex := r.ex, vals := r.vals }) rfl g

theorem rowHolds_fun (r : Row) : rowHolds r = rh r.ex r.vals := funext (rowHolds_eq_rh r)

theorem options_vals {m : Nat} {cols : List Col} {r r' : Row} {read : Src → Option Val}
    {w : Write} (h : r.vals = r'.vals) :
    w.options m cols r read = w.options m cols r' read := by
  simp [Write.options, Row.get, h]

/-- The successors of a row with owners are those of the row without, with its owners: the
ones the step binds on a create, the row's own otherwise. -/
theorem post_owners {a : Act} {m : Nat} {e : Ent}
    (hcopy : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) (os : List (Option Nat))
    (r : Row) :
    a.post m e rowHolds (fun _ _ _ => none) os r =
      (a.post m e rowHolds (fun _ _ _ => none) [] { ex := r.ex, vals := r.vals }).map
        (fun x => { x with owners := if a.kind = .create then os else r.owners,
                           runs := if a.kind = .create then [] else r.runs }) := by
  have hown : ∀ w ∈ a.writes, w.ownCopy = none := by
    intro w hw
    simp only [Write.ownCopy]
    split
    · rename_i c hc
      have := hcopy w hw c (by simp [hc])
      simp [this]
    · rfl
  cases hk : a.kind with
  | delete =>
    simp only [Act.post, hk, rowHolds_eq_rh]
    split <;> simp
  | create =>
    simp only [Act.post, hk, ↓reduceIte, options_vals (r := r) (r' := { ex := r.ex, vals := r.vals }) rfl]
    rw [List.map_filterMap]
    apply filterMap_congr'
    intro pick _
    simp only [Row.get, rowHolds_fun]
    split <;> simp_all
  | update =>
    simp only [Act.post, hk, ↓reduceIte, reduceCtorEq, options_vals (r := r) (r' := { ex := r.ex, vals := r.vals }) rfl]
    rw [List.map_filterMap]
    apply filterMap_congr'
    intro pick _
    simp only [Row.get, rowHolds_fun]
    split <;> simp_all

end RdraIsh.Deep
