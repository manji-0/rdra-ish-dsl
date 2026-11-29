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

/-! ## The owners an action assigns, apart from its row part -/

variable {T : TS}

theorem setV_comm {t : Built.State} {v w k j x y : Nat} (h : v ≠ w) :
    setV (setV t v k x) w j y = setV (setV t w j y) v k x := by
  simp only [setV, List.getD_eq_getElem?_getD, List.getElem?_set_ne h, List.getElem?_set_ne (Ne.symm h)]
  exact List.set_comm _ _ h

/-- The value an owner assignment writes under binding `bd` (`TS.effStep`). -/
def ownerVal (T : TS) (bd : List Nat) (v : Nat) : Built.Rhs → Nat
  | .lit x => x
  | .param q =>
    match (T.var? v).map (·.dom) with
    | some (Dom.inst _ true) => bd.getD q 0 + 1
    | _ => bd.getD q 0

/-- The owner assignments of a list of effects, applied at slot `k`. -/
def setOwners (T : TS) (bd : List Nat) (k : Nat) (os : List Eff) (t : Built.State) : Built.State :=
  os.foldl (fun t e => match e with
    | .assign v _ rhs => setV t v k (ownerVal T bd v rhs)
    | _ => t) t

/-- A var no step of the row part sets: not an entity's existence nor a column. -/
def NotRowVar (T : TS) (w : Nat) : Prop :=
  (∀ e' en, T.ent? e' = some en → en.exists ≠ w) ∧
    ∀ x, T.var? w = some x → ∀ e n b', x.kind ≠ .column e n b'

/-- A step of the row part commutes with setting a var it does not set. -/
theorem effStep_setV {bi : Nat} {a : Action} {bd : List Nat} {S : Built.State} {e : Eff}
    (he : Built.Eff.local T bi e) {w j x : Nat} (hw : NotRowVar T w) (t : Built.State)
    (del : List Nat) (ch : List (Nat × Nat × List Nat)) :
    T.effStep a bd S (setV t w j x, del, ch) e =
      (setV (T.effStep a bd S (t, del, ch) e).1 w j x, (T.effStep a bd S (t, del, ch) e).2) := by
  have hcol : ∀ v, Built.Eff.local T bi e → (∃ y, T.var? v = some y ∧ ∃ n b', y.kind = .column bi n b') →
      v ≠ w := by
    intro v _ ⟨y, hy, n, b', hk⟩ hvw
    subst hvw
    exact hw.2 y hy bi n b' hk
  match e, he with
  | .create 0, _ =>
    simp only [TS.effStep]
    split
    · rename_i en hen
      rw [setV_comm (Ne.symm (Ne.symm (hw.1 _ en hen)))]
    · rfl
  | .delete 0, _ => rfl
  | .assign v 0 (.lit y), he =>
    simp only [Built.Eff.local] at he
    have hvw : v ≠ w := by
      cases hv : T.var? v with
      | none => simp [hv] at he
      | some z =>
        simp only [hv] at he
        split at he
        · rename_i e' n b' hk
          simp only [beq_iff_eq] at he
          subst he
          exact hcol v (by simp [Built.Eff.local, hv, hk]) ⟨z, hv, n, b', hk⟩
        · cases he
    simp only [TS.effStep]
    rw [setV_comm hvw]
  | .trans v 0 arms, he =>
    simp only [Built.Eff.local] at he
    have hvw : v ≠ w := by
      cases hv : T.var? v with
      | none => simp [hv] at he
      | some z =>
        simp only [hv] at he
        split at he
        · rename_i e' n b' hk
          simp only [beq_iff_eq] at he
          subst he
          exact hcol v (by simp [Built.Eff.local, hv, hk]) ⟨z, hv, n, b', hk⟩
        · cases he
    simp only [TS.effStep]
    split
    · rfl
    · rw [setV_comm hvw]
    · rfl
  | .choose v 0 vs, _ => rfl

/-- An owner assignment: `assign v 0 rhs` on a var no row step sets. -/
def OwnerEff (T : TS) (e : Eff) : Prop :=
  ∃ v rhs, e = .assign v 0 rhs ∧ NotRowVar T v

theorem setOwners_cons (bd : List Nat) (k : Nat) (v p : Nat) (rhs : Built.Rhs) (P : List Eff)
    (t : Built.State) :
    setOwners T bd k (.assign v p rhs :: P) t = setOwners T bd k P (setV t v k (ownerVal T bd v rhs)) := rfl

theorem setOwners_append (bd : List Nat) (k : Nat) (P Q : List Eff) (t : Built.State) :
    setOwners T bd k (P ++ Q) t = setOwners T bd k Q (setOwners T bd k P t) := by
  simp [setOwners, List.foldl_append]

theorem effStep_setOwners {bi : Nat} {a : Action} {bd : List Nat} {S : Built.State} {e : Eff}
    (he : Built.Eff.local T bi e) (k : Nat) :
    ∀ (P : List Eff), (∀ o ∈ P, OwnerEff T o) → ∀ (t : Built.State) del ch,
      T.effStep a bd S (setOwners T bd k P t, del, ch) e =
        (setOwners T bd k P (T.effStep a bd S (t, del, ch) e).1, (T.effStep a bd S (t, del, ch) e).2)
  | [], _, t, del, ch => rfl
  | o :: P, hP, t, del, ch => by
    obtain ⟨v, rhs, rfl, hv⟩ := hP o (List.mem_cons_self ..)
    rw [setOwners_cons, effStep_setOwners he k P (fun o ho => hP o (List.mem_cons_of_mem _ ho)),
      effStep_setV he hv, setOwners_cons]

/-- The row part of an action steps as the stripped action does. -/
theorem effStep_strip {bi : Nat} {b : Action} {bd : List Nat} {k : Nat} {S : Built.State}
    {e : Eff} (he : Built.Eff.local T bi e) (hp : b.params ≠ []) (hk : bd.getD 0 0 = k)
    (acc : Built.TS.Acc) :
    T.effStep b bd S acc e = T.effStep (strip T b) [k] S acc e := by
  obtain ⟨t, del, ch⟩ := acc
  have hpar : (b.params.getD 0 ⟨0, .existing⟩) = ((strip T b).params.getD 0 ⟨0, .existing⟩) := by
    cases hb : b.params with
    | nil => exact absurd hb hp
    | cons p ps => simp [strip, hb]
  match e, he with
  | .create 0, _ => simp only [TS.effStep, hpar, hk]; rfl
  | .delete 0, _ => rfl
  | .assign v 0 (.lit y), _ => simp only [TS.effStep, hk]; rfl
  | .trans v 0 arms, _ => simp only [TS.effStep, hk]; rfl
  | .choose v 0 vs, _ => rfl

/-- The fold of an action's effects is the fold of its row part, with its owner assignments
applied after. -/
theorem fold_owners {bi : Nat} {b : Action} {bd : List Nat} {k : Nat} {S : Built.State}
    (hp : b.params ≠ []) (hk : bd.getD 0 0 = k) :
    ∀ (E : List Eff), (∀ e ∈ E, isOwnerAssign T e = false → Built.Eff.local T bi e) →
      (∀ e ∈ E, isOwnerAssign T e = true → OwnerEff T e) →
      ∀ (P : List Eff), (∀ o ∈ P, OwnerEff T o) → ∀ (t : Built.State) del ch,
      E.foldl (T.effStep b bd S) (setOwners T bd k P t, del, ch) =
        let r := (E.filter fun e => !isOwnerAssign T e).foldl (T.effStep (strip T b) [k] S)
          (t, del, ch)
        (setOwners T bd k (P ++ E.filter (isOwnerAssign T)) r.1, r.2)
  | [], _, _, P, _, t, del, ch => by simp
  | e :: E, hl, ho, P, hP, t, del, ch => by
    have hl' : ∀ e ∈ E, isOwnerAssign T e = false → Built.Eff.local T bi e :=
      fun e he => hl e (List.mem_cons_of_mem _ he)
    have ho' : ∀ e ∈ E, isOwnerAssign T e = true → OwnerEff T e :=
      fun e he => ho e (List.mem_cons_of_mem _ he)
    cases hoe : isOwnerAssign T e with
    | true =>
      obtain ⟨v, rhs, rfl, hv⟩ := ho _ (List.mem_cons_self ..) hoe
      have hstep : T.effStep b bd S (setOwners T bd k P t, del, ch) (.assign v 0 rhs) =
          (setOwners T bd k (P ++ [.assign v 0 rhs]) t, del, ch) := by
        rw [setOwners_append]
        simp only [TS.effStep, hk, setOwners, List.foldl_cons, List.foldl_nil]
        try (cases rhs <;> rfl)
      simp only [List.foldl_cons, hstep, List.filter_cons, hoe, Bool.not_true, Bool.false_eq_true,
        ↓reduceIte]
      have h := fold_owners (S := S) hp hk E hl' ho' (P ++ [Eff.assign v 0 rhs])
        (fun o hm => by
          rcases List.mem_append.mp hm with hm | hm
          · exact hP o hm
          · simp at hm; subst hm; exact ⟨v, rhs, rfl, hv⟩) t del ch
      rw [h]
      simp
    | false =>
      have he := hl e (List.mem_cons_self ..) hoe
      simp only [List.foldl_cons, List.filter_cons, hoe, Bool.not_false, ↓reduceIte,
        Bool.false_eq_true]
      rw [effStep_setOwners he k P hP, effStep_strip he hp hk]
      have := fold_owners (S := S) hp hk E hl' ho' P hP (T.effStep (strip T b) [k] S (t, del, ch) e).1
        (T.effStep (strip T b) [k] S (t, del, ch) e).2.1 (T.effStep (strip T b) [k] S (t, del, ch) e).2.2
      simp only at this
      exact this

end RdraIsh.Deep
