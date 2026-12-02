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
    (_hcopy : OwnCopies a) (os : List (Option Nat))
    (r : Row) :
    a.post m e rowHolds (fun _ _ _ => none) os r =
      (a.post m e rowHolds (fun _ _ _ => none) [] { ex := r.ex, vals := r.vals }).map
        (fun x => { x with owners := if a.kind = .create then os else r.owners,
                           runs := if a.kind = .create then [] else r.runs }) := by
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
    ∀ x, T.var? w = some x → (∀ e n b', x.kind ≠ .column e n b') ∧ ∀ e, x.kind ≠ .exists e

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
    exact (hw.2 y hy).1 bi n b' hk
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

/-- A var setting an owner never touches. -/
def OffOwners (T : TS) (os : List Eff) (w : Nat) : Prop :=
  ∀ o ∈ os, ∀ v p rhs, o = .assign v p rhs → v ≠ w

theorem setOwners_setV (bd : List Nat) (k : Nat) :
    ∀ (os : List Eff) {w j x : Nat}, OffOwners T os w → ∀ t : Built.State,
      setOwners T bd k os (setV t w j x) = setV (setOwners T bd k os t) w j x
  | [], _, _, _, _, _ => rfl
  | o :: os, w, j, x, h, t => by
    have h' : OffOwners T os w := fun o' ho' => h o' (List.mem_cons_of_mem _ ho')
    cases o with
    | assign v p rhs =>
      rw [setOwners_cons, setOwners_cons, ← setOwners_setV bd k os h',
        setV_comm (h _ (List.mem_cons_self ..) v p rhs rfl).symm]
    | _ => exact setOwners_setV bd k os h' t

/-- A column var of built entity `bi`. -/
def ColVar (T : TS) (bi v : Nat) : Prop :=
  ∃ y, T.var? v = some y ∧ ∃ n b', y.kind = .column bi n b'

/-- The fold of local effects deletes only param 0 and leaves choices on param 0 of column
vars. -/
theorem fold_inv {bi : Nat} {a : Action} {bd : List Nat} {S : Built.State} :
    ∀ (E : List Eff), (∀ e ∈ E, Built.Eff.local T bi e) → ∀ (t : Built.State) del ch,
      (∀ p ∈ del, p = 0) → (∀ c ∈ ch, c.2.1 = 0 ∧ ColVar T bi c.1) →
      (∀ p ∈ (E.foldl (T.effStep a bd S) (t, del, ch)).2.1, p = 0) ∧
        ∀ c ∈ (E.foldl (T.effStep a bd S) (t, del, ch)).2.2, c.2.1 = 0 ∧ ColVar T bi c.1
  | [], _, _, _, _, hd, hc => ⟨hd, hc⟩
  | e :: E, hl, t, del, ch, hd, hc => by
    have hl' := fun e he => hl e (List.mem_cons_of_mem _ he)
    have he := hl e (List.mem_cons_self ..)
    simp only [List.foldl_cons]
    have hcolv : ∀ v, (match T.var? v with
        | some x => match x.kind with
          | .column e' _ _ => e' == bi
          | _ => false
        | none => false) = true → ColVar T bi v := by
      intro v hv
      cases hx : T.var? v with
      | none => simp [hx] at hv
      | some x =>
        simp only [hx] at hv
        split at hv
        · rename_i e' n b' hk
          simp only [beq_iff_eq] at hv
          subst hv
          exact ⟨x, hx, n, b', hk⟩
        · cases hv
    match e, he with
    | .create 0, _ =>
      simp only [TS.effStep]
      split <;> exact fold_inv E hl' _ _ _ hd hc
    | .delete 0, _ =>
      exact fold_inv E hl' _ _ _ (fun p hp => by
        rcases List.mem_append.mp hp with hp | hp
        · exact hd p hp
        · simpa using hp) hc
    | .assign v 0 (.lit y), _ => exact fold_inv E hl' _ _ _ hd hc
    | .trans v 0 arms, he =>
      simp only [TS.effStep]
      split
      · exact fold_inv E hl' _ _ _ hd hc
      · exact fold_inv E hl' _ _ _ hd hc
      · exact fold_inv E hl' _ _ _ hd (fun c hc' => by
          rcases List.mem_append.mp hc' with hc' | hc'
          · exact hc c hc'
          · simp at hc'; subst hc'; exact ⟨rfl, hcolv v he⟩)
    | .choose v 0 vs, he =>
      exact fold_inv E hl' _ _ _ hd (fun c hc' => by
        rcases List.mem_append.mp hc' with hc' | hc'
        · exact hc c hc'
        · simp at hc'; subst hc'; exact ⟨rfl, hcolv v he⟩)

theorem applyPick_setOwners (bd : List Nat) (k : Nat) (os : List Eff) :
    ∀ (pk : List (Nat × Nat × Nat)), (∀ q ∈ pk, OffOwners T os q.1) → ∀ t : Built.State,
      TS.applyPick (setOwners T bd k os t) pk = setOwners T bd k os (TS.applyPick t pk)
  | [], _, _ => rfl
  | (v, j, x) :: pk, h, t => by
    simp only [TS.applyPick, List.foldl_cons] at *
    rw [← setOwners_setV bd k os (h _ (List.mem_cons_self ..))]
    exact applyPick_setOwners bd k os pk (fun q hq => h q (List.mem_cons_of_mem _ hq)) _


theorem foldl_setV_setOwners (bd : List Nat) (k : Nat) (os : List Eff) (j : Nat) (val : Nat → Nat) :
    ∀ (cs : List Nat), (∀ c ∈ cs, OffOwners T os c) → ∀ t : Built.State,
      cs.foldl (fun t v => setV t v j (val v)) (setOwners T bd k os t) =
        setOwners T bd k os (cs.foldl (fun t v => setV t v j (val v)) t)
  | [], _, _ => rfl
  | c :: cs, h, t => by
    simp only [List.foldl_cons]
    rw [← setOwners_setV bd k os (h c (List.mem_cons_self ..))]
    exact foldl_setV_setOwners bd k os j val cs (fun c hc => h c (List.mem_cons_of_mem _ hc)) _

/-- No owner assignment names an existence or a column var. -/
def OwnersApart (T : TS) (os : List Eff) : Prop :=
  ∀ e' en, T.ent? e' = some en → OffOwners T os en.exists ∧ ∀ c ∈ en.columns, OffOwners T os c

theorem delStep_setOwners {a : Action} {bd : List Nat} (k : Nat) {os : List Eff}
    (hoff : OwnersApart T os) (p : Nat) (t : Built.State) :
    T.delStep a bd (setOwners T bd k os t) p = setOwners T bd k os (T.delStep a bd t p) := by
  simp only [TS.delStep]
  split
  · rename_i en hen
    rw [foldl_setV_setOwners bd k os _ _ en.columns (hoff _ en hen).2,
      ← setOwners_setV bd k os (hoff _ en hen).1]
  · rfl

theorem delStep_strip {b : Action} {bd : List Nat} {k : Nat} (hp : b.params ≠ [])
    (hk : bd.getD 0 0 = k) (t : Built.State) :
    T.delStep b bd t 0 = T.delStep (strip T b) [k] t 0 := by
  have hpar : (b.params.getD 0 ⟨0, .existing⟩) = ((strip T b).params.getD 0 ⟨0, .existing⟩) := by
    cases hb : b.params with
    | nil => exact absurd hb hp
    | cons p ps => simp [strip, hb]
  simp only [TS.delStep, hpar, hk]
  rfl

theorem dels_setOwners {b : Action} {bd : List Nat} {k : Nat} (hp : b.params ≠ [])
    (hk : bd.getD 0 0 = k) {os : List Eff} (hoff : OwnersApart T os) :
    ∀ (del : List Nat), (∀ p ∈ del, p = 0) → ∀ t : Built.State,
      del.foldl (T.delStep b bd) (setOwners T bd k os t) =
        setOwners T bd k os (del.foldl (T.delStep (strip T b) [k]) t)
  | [], _, _ => rfl
  | p :: del, hd, t => by
    obtain rfl := hd p (List.mem_cons_self ..)
    simp only [List.foldl_cons]
    rw [delStep_setOwners k hoff, delStep_strip hp hk]
    exact dels_setOwners hp hk hoff del (fun q hq => hd q (List.mem_cons_of_mem _ hq)) _

/-- The successors of an action are those of its row part, with its owner assignments
applied. -/
theorem effects_owners {bi : Nat} {b : Action} {bd : List Nat} {k : Nat} {S : Built.State}
    (hp : b.params ≠ []) (hk : bd.getD 0 0 = k)
    (hl : ∀ e ∈ b.effects, isOwnerAssign T e = false → Built.Eff.local T bi e)
    (ho : ∀ e ∈ b.effects, isOwnerAssign T e = true → OwnerEff T e)
    (hoff : OwnersApart T (b.effects.filter (isOwnerAssign T)))
    (hcol : ∀ v, ColVar T bi v → OffOwners T (b.effects.filter (isOwnerAssign T)) v) :
    T.effects b bd S =
      (T.effects (strip T b) [k] S).map (setOwners T bd k (b.effects.filter (isOwnerAssign T))) := by
  have hf := fold_owners (S := S) hp hk b.effects hl ho [] (fun _ h => by simp at h) S [] []
  rw [show setOwners T bd k [] S = S from rfl] at hf
  have hloc : ∀ e ∈ (strip T b).effects, Built.Eff.local T bi e := by
    intro e he
    simp only [strip, List.mem_filter] at he
    exact hl e he.1 (by simpa using he.2)
  obtain ⟨hd, hc⟩ := fold_inv (a := strip T b) (bd := [k]) (S := S) (strip T b).effects hloc S [] []
    (by simp) (by simp)
  have hstrip : (strip T b).effects = b.effects.filter (fun e => !isOwnerAssign T e) := rfl
  simp only [TS.effects]
  rw [hf, hstrip]
  simp only [List.nil_append]
  generalize hr : List.foldl (T.effStep (strip T b) [k] S) (S, [], [])
    (List.filter (fun e => !isOwnerAssign T e) b.effects) = r
  rw [hstrip, hr] at hd hc
  obtain ⟨t₀, del₀, ch₀⟩ := r
  simp only at hd hc ⊢
  rw [dels_setOwners hp hk hoff del₀ hd, List.map_map]
  have hch : (List.filter (fun x => !del₀.contains x.2.1) ch₀).map
      (fun x => (x.1, bd.getD x.2.1 0, x.2.2)) =
      (List.filter (fun x => !del₀.contains x.2.1) ch₀).map
      (fun x => (x.1, [k].getD x.2.1 0, x.2.2)) := by
    apply List.map_congr_left
    intro c hcm
    have := (hc c (List.mem_filter.mp hcm).1).1
    have hk' : bd[0]?.getD 0 = k := by simpa [List.getD_eq_getElem?_getD] using hk
    simp [this, hk']
  rw [hch]
  apply List.map_congr_left
  intro pk hpk
  simp only [Function.comp]
  apply applyPick_setOwners
  intro q hq
  obtain ⟨c', hc', h1⟩ := mem_picks_var _ pk hpk q hq
  simp only [List.mem_map, List.mem_filter] at hc'
  obtain ⟨c, ⟨hcm, -⟩, rfl⟩ := hc'
  rw [h1]
  exact hcol _ (hc c hcm).2

/-! ## Guards: the row part on param 0, D9 on the pre-state -/

theorem operand_params {e : Nat} {x : Built.Term} (hx : Built.Term.local T e x)
    {s t : Built.State} {bd : List Nat} {bound : List Nat} :
    T.operand s t bd bound x = T.operand s t [bd.getD 0 0] bound x := by
  match x, hx with
  | .slot v (.param 0), _ => simp [TS.operand, TS.slotAt]
  | .slot v (.next 0), _ => simp [TS.operand, TS.slotAt]
  | .lit _, _ => rfl
  | .int _, _ => rfl

theorem eval_params {e : Nat} {s t : Built.State} {bd : List Nat} :
    ∀ (p : Built.Pred), Built.Pred.local T e p → ∀ bound,
      T.eval s t bd bound p = T.eval s t [bd.getD 0 0] bound p
  | .tt, _, _ => by simp [TS.eval]
  | .ff, _, _ => by simp [TS.eval]
  | .cmp l op r, h, bound => by
    simp only [Built.Pred.local, Bool.and_eq_true] at h
    simp only [TS.eval]
    rw [operand_params h.1 (bd := bd), operand_params h.2 (bd := bd)]
  | .inn x ys, h, bound => by
    simp only [Built.Pred.local, Bool.and_eq_true, List.all_eq_true] at h
    simp only [TS.eval]
    rw [operand_params h.1 (bd := bd)]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_params (h.2 y hy) (bd := bd)]
  | .not p, h, bound => by
    simp only [Built.Pred.local] at h
    simp only [TS.eval]
    rw [eval_params p h bound]
  | .and ps, h, bound => by
    simp only [Built.Pred.local, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_params p (h ⟨p, hp⟩ (List.mem_attach _ _)) bound
  | .or ps, h, bound => by
    simp only [Built.Pred.local, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_params p (h ⟨p, hp⟩ (List.mem_attach _ _)) bound
  | .all _ _, h, _ => by simp [Built.Pred.local] at h
  | .any _ _, h, _ => by simp [Built.Pred.local] at h
  | .count _ _ _ _, h, _ => by simp [Built.Pred.local] at h

theorem getV_setOwners_ofEnt {bi : Nat} {bd : List Nat} {k : Nat} {os : List Eff}
    (hos : ∀ o ∈ os, OwnerEff T o) {v : Nat} (hv : OfEnt T bi v) (j : Nat) :
    ∀ t : Built.State, getV (setOwners T bd k os t) v j = getV t v j := by
  induction os with
  | nil => intro t; rfl
  | cons o os ih =>
    intro t
    obtain ⟨w, rhs, rfl, hw⟩ := hos o (List.mem_cons_self ..)
    rw [setOwners_cons, ih (fun o ho => hos o (List.mem_cons_of_mem _ ho))]
    have hne : w ≠ v := by
      intro hwv
      subst hwv
      obtain ⟨y, hy, hk⟩ := hv
      rcases hk with hk | ⟨n, b', hk⟩
      · exact (hw.2 y hy).2 bi hk
      · exact (hw.2 y hy).1 bi n b' hk
    exact getV_setV_ne (Or.inl hne)

/-! ## The row part commutes with what leaves the row vars alone -/

/-- An existence or a column var. -/
def RowVar (T : TS) (v : Nat) : Prop :=
  ∃ y, T.var? v = some y ∧ ((∃ e, y.kind = .exists e) ∨ ∃ e n b', y.kind = .column e n b')

/-- An operation on built states that commutes with setting a row var and reads the column
vars as they are. -/
structure RowComm (T : TS) (F : Built.State → Built.State) : Prop where
  setV : ∀ t v j x, RowVar T v → F (setV t v j x) = setV (F t) v j x
  getV : ∀ t v j, RowVar T v → getV (F t) v j = getV t v j

theorem rowVar_of_local {bi v : Nat} (h : (match T.var? v with
    | some x => match x.kind with
      | .column e' _ _ => e' == bi
      | _ => false
    | none => false) = true) : RowVar T v := by
  cases hx : T.var? v with
  | none => simp [hx] at h
  | some x =>
    simp only [hx] at h
    split at h
    · rename_i e' n b' hk
      exact ⟨x, hx, Or.inr ⟨e', n, b', hk⟩⟩
    · cases h

theorem effStep_comm {bi : Nat} {a : Action} {bd : List Nat} {F : Built.State → Built.State}
    (hF : RowComm T F) (hent : ∀ e' en, T.ent? e' = some en → RowVar T en.exists)
    {S : Built.State} {e : Eff} (he : Built.Eff.local T bi e) (t : Built.State) del ch :
    T.effStep a bd (F S) (F t, del, ch) e =
      (F (T.effStep a bd S (t, del, ch) e).1, (T.effStep a bd S (t, del, ch) e).2) := by
  match e, he with
  | .create 0, _ =>
    simp only [TS.effStep]
    split
    · rename_i en hen
      rw [hF.setV _ _ _ _ (hent _ en hen)]
    · rfl
  | .delete 0, _ => rfl
  | .assign v 0 (.lit y), he =>
    simp only [Built.Eff.local] at he
    simp only [TS.effStep]
    rw [hF.setV _ _ _ _ (rowVar_of_local he)]
  | .trans v 0 arms, he =>
    simp only [Built.Eff.local] at he
    simp only [TS.effStep, hF.getV _ _ _ (rowVar_of_local he)]
    split
    · rfl
    · rw [hF.setV _ _ _ _ (rowVar_of_local he)]
    · rfl
  | .choose v 0 vs, _ => rfl

theorem fold_comm {bi : Nat} {a : Action} {bd : List Nat} {F : Built.State → Built.State}
    (hF : RowComm T F) (hent : ∀ e' en, T.ent? e' = some en → RowVar T en.exists)
    {S : Built.State} :
    ∀ (E : List Eff), (∀ e ∈ E, Built.Eff.local T bi e) → ∀ (t : Built.State) del ch,
      E.foldl (T.effStep a bd (F S)) (F t, del, ch) =
        (F (E.foldl (T.effStep a bd S) (t, del, ch)).1, (E.foldl (T.effStep a bd S) (t, del, ch)).2)
  | [], _, _, _, _ => rfl
  | e :: E, hl, t, del, ch => by
    simp only [List.foldl_cons]
    rw [effStep_comm hF hent (hl e (List.mem_cons_self ..))]
    exact fold_comm hF hent E (fun e he => hl e (List.mem_cons_of_mem _ he)) _ _ _

theorem delStep_comm {a : Action} {bd : List Nat} {F : Built.State → Built.State}
    (hF : RowComm T F) (hent : ∀ e' en, T.ent? e' = some en →
      RowVar T en.exists ∧ ∀ c ∈ en.columns, RowVar T c) (p : Nat) (t : Built.State) :
    T.delStep a bd (F t) p = F (T.delStep a bd t p) := by
  simp only [TS.delStep]
  split
  · rename_i en hen
    have hcols : ∀ (cs : List Nat), (∀ c ∈ cs, RowVar T c) → ∀ t,
        cs.foldl (fun t v => setV t v (bd.getD p 0) ((T.var? v).map (·.base) |>.getD 0)) (F t) =
          F (cs.foldl (fun t v => setV t v (bd.getD p 0) ((T.var? v).map (·.base) |>.getD 0)) t) := by
      intro cs
      induction cs with
      | nil => intro _ _; rfl
      | cons c cs ih =>
        intro hc t
        simp only [List.foldl_cons]
        rw [← hF.setV _ _ _ _ (hc c (List.mem_cons_self ..))]
        exact ih (fun c h => hc c (List.mem_cons_of_mem _ h)) _
    rw [hcols en.columns (hent _ en hen).2, hF.setV _ _ _ _ (hent _ en hen).1]
  · rfl

theorem applyPick_comm {F : Built.State → Built.State} (hF : RowComm T F) :
    ∀ (pk : List (Nat × Nat × Nat)), (∀ q ∈ pk, RowVar T q.1) → ∀ t : Built.State,
      TS.applyPick (F t) pk = F (TS.applyPick t pk)
  | [], _, _ => rfl
  | (v, j, x) :: pk, h, t => by
    simp only [TS.applyPick, List.foldl_cons] at *
    rw [← hF.setV _ _ _ _ (h _ (List.mem_cons_self ..))]
    exact applyPick_comm hF pk (fun q hq => h q (List.mem_cons_of_mem _ hq)) _

/-- The successors of a row-local action from `F S` are `F` of those from `S`. -/
theorem effects_comm {bi : Nat} {a : Action} {bd : List Nat} {F : Built.State → Built.State}
    (hF : RowComm T F) (hent : ∀ e' en, T.ent? e' = some en →
      RowVar T en.exists ∧ ∀ c ∈ en.columns, RowVar T c)
    (hl : ∀ e ∈ a.effects, Built.Eff.local T bi e) (S : Built.State) :
    T.effects a bd (F S) = (T.effects a bd S).map F := by
  simp only [TS.effects]
  rw [show (F S, ([] : List Nat), ([] : List (Nat × Nat × List Nat))) = (F S, [], []) from rfl,
    fold_comm hF (fun e' en h => (hent e' en h).1) a.effects hl S [] []]
  obtain ⟨hd, hc⟩ := fold_inv (a := a) (bd := bd) (S := S) a.effects hl S [] [] (by simp) (by simp)
  generalize hr : List.foldl (T.effStep a bd S) (S, [], []) a.effects = r
  rw [hr] at hd hc
  obtain ⟨t₀, del₀, ch₀⟩ := r
  simp only at hd hc ⊢
  have hdel : ∀ (del : List Nat) t, del.foldl (T.delStep a bd) (F t) = F (del.foldl (T.delStep a bd) t) := by
    intro del
    induction del with
    | nil => intro _; rfl
    | cons p del ih =>
      intro t
      simp only [List.foldl_cons]
      rw [delStep_comm hF hent]
      exact ih _
  rw [hdel, List.map_map]
  apply List.map_congr_left
  intro pk hpk
  simp only [Function.comp]
  apply applyPick_comm hF
  intro q hq
  obtain ⟨c', hc', h1⟩ := mem_picks_var _ pk hpk q hq
  simp only [List.mem_map, List.mem_filter] at hc'
  obtain ⟨c, ⟨hcm, -⟩, rfl⟩ := hc'
  rw [h1]
  obtain ⟨y, hy, n, b', hk⟩ := (hc c hcm).2
  exact ⟨y, hy, Or.inr ⟨bi, n, b', hk⟩⟩

/-! ## The encoding with owners -/

/-- A map of a built state's columns by index. -/
def zmap (g : Nat → List Nat → List Nat) (t : Built.State) : Built.State :=
  t.zipIdx.map fun p => g p.2 p.1

theorem zmap_length (g : Nat → List Nat → List Nat) (t : Built.State) :
    (zmap g t).length = t.length := by simp [zmap]

theorem zmap_getD (g : Nat → List Nat → List Nat) (t : Built.State) {v : Nat}
    (hv : v < t.length) : (zmap g t).getD v [] = g v (t.getD v []) := by
  simp [zmap, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hv]

theorem zmap_setV {g : Nat → List Nat → List Nat} {v : Nat} (hg : ∀ col, g v col = col)
    (t : Built.State) (j x : Nat) : zmap g (setV t v j x) = setV (zmap g t) v j x := by
  apply List.ext_getElem
  · simp [zmap, setV]
  · intro w h1 h2
    simp only [zmap, setV, List.getElem_map, List.getElem_zipIdx, List.getElem_set,
      List.getD_eq_getElem?_getD, List.length_zipIdx, List.length_set] at h1 h2 ⊢
    by_cases hw : v = w
    · subst hw
      simp only [↓reduceIte, hg]
      have hv : v < t.length := by simpa using h2
      simp [List.getElem?_eq_getElem hv, hg]
    · simp [hw]

theorem getV_zmap {g : Nat → List Nat → List Nat} {v : Nat} (hg : ∀ col, g v col = col)
    (t : Built.State) (j : Nat) : getV (zmap g t) v j = getV t v j := by
  by_cases hv : v < t.length
  · simp only [getV]; rw [zmap_getD g t hv, hg]
  · have : ¬ v < (zmap g t).length := by rw [zmap_length]; exact hv
    simp [getV, List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt hv),
      List.getElem?_eq_none (Nat.le_of_not_lt this)]

/-- The model key of child entity `e` whose parent is built entity `pb`. -/
def keyIdx (M : Model) (T : TS) (e : Ent) (pb : Nat) : Option Nat :=
  e.keys.findIdx? fun k => bent M T k.parent == some pb

/-- An owner as its var holds it (`Domain::of_slot`). -/
def encOwner (k : Key) : Option Nat → Nat
  | none => 0
  | some q => if k.optional then q + 1 else q

/-- The encoded owner, at slot `j`, of the child built entity `c` on its key to `p`. -/
def ownerAt (M : Model) (T : TS) (s : State) (c p j : Nat) : Option Nat :=
  (ment M T c).bind fun i => (M.ents[i]?).bind fun e => (keyIdx M T e p).bind fun ki =>
    e.keys[ki]?.map fun key => encOwner key ((s.row i j).owners.getD ki key.base)

/-- The owner columns of model state `s`, over a built state. -/
def ownerCols (M : Model) (T : TS) (s : State) (v : Nat) (col : List Nat) : List Nat :=
  match T.var? v with
  | some x => match x.kind with
    | .owner c p => match T.ent? c with
      | some en => (List.range en.slots).map fun j => (ownerAt M T s c p j).getD x.base
      | none => col
    | _ => col
  | none => col

/-- The encoding of `Core₁`: `enc`, with each owner var at its row's encoded owner. -/
def enc1 (M : Model) (T : TS) (s : State) : Built.State := zmap (ownerCols M T s) (enc M T s)

theorem ownerCols_row {M : Model} {s : State} {v : Nat} (hv : RowVar T v) (col : List Nat) :
    ownerCols M T s v col = col := by
  obtain ⟨y, hy, hk⟩ := hv
  simp only [ownerCols, hy]
  rcases hk with ⟨e, hk⟩ | ⟨e, n, b', hk⟩ <;> simp [hk]

theorem rowComm_ovl (M : Model) (s : State) : RowComm T (zmap (ownerCols M T s)) :=
  ⟨fun t v j x hv => zmap_setV (fun col => ownerCols_row hv col) t j x,
   fun t v j hv => getV_zmap (fun col => ownerCols_row hv col) t j⟩

theorem slotOf_encOwner {key : Key} {o : Option Nat} (hm : key.optional = false → o.isSome)
    (pb q : Nat) : ((Dom.inst pb key.optional).slotOf (encOwner key o) == some q) = (o == some q) := by
  cases o with
  | none =>
    cases hk : key.optional
    · simp [hk] at hm
    · simp [Dom.slotOf, encOwner, hk]
  | some r =>
    cases hk : key.optional <;> simp [Dom.slotOf, encOwner, hk]

theorem all_range {α : Type} (g : α → Bool) (d : α) :
    ∀ (l : List α), l.all g = (List.range l.length).all fun j => g (l.getD j d)
  | [] => rfl
  | x :: l => by
    rw [List.length_cons, List.range_succ_eq_map, List.all_cons, List.all_cons, all_range g d l,
      List.all_map]
    simp [Function.comp_def, List.getD_eq_getElem?_getD]

theorem getV_enc1_row {M : Model} {s : State} {v : Nat} (hv : RowVar T v) (j : Nat) :
    getV (enc1 M T s) v j = getV (enc M T s) v j :=
  getV_zmap (fun col => ownerCols_row hv col) _ j

theorem getV_enc1_owner {M : Model} {s : State} {v c p j : Nat} {x : Var} {en : Built.Ent}
    (hx : T.var? v = some x) (hk : x.kind = .owner c p) (hen : T.ent? c = some en)
    (hj : j < en.slots) : getV (enc1 M T s) v j = (ownerAt M T s c p j).getD x.base := by
  have hv : v < (enc M T s).length := by
    rw [enc_length]; exact (List.getElem?_eq_some_iff.mp hx).1
  simp only [getV, enc1]
  rw [zmap_getD _ _ hv]
  simp [ownerCols, hx, hk, hen, List.getD_eq_getElem?_getD, List.getElem?_range hj]

/-- The invariant of `Core₁`: `Inv`'s, but each row has an owner per key, a mandatory one
linked. -/
def Inv1 (M : Model) (T : TS) (m : Nat) (s : State) : Prop :=
  ∀ bi en i e, T.ent? bi = some en → ment M T bi = some i → M.ents[i]? = some e →
    i < s.length ∧ (s.rows i).length = en.slots ∧
    ∀ r ∈ s.rows i, r.runs = [] ∧ r.owners.length = e.keys.length ∧
      (∀ ki key, e.keys[ki]? = some key → key.optional = false → (r.owners.getD ki key.base).isSome) ∧
      (encRow T bi e r).isSome ∧
      (r.ex = .present → r.vals ∈ rowVals T m bi e) ∧ (r.ex ≠ .present → r.vals = e.baseVals) ∧
      (r.ex = .absent → r.owners = e.baseOwners)

/-- The guard of D9 on one key, as the build writes it, reads on `enc1 s` what the model's
delete guard reads on `s`: no present row of the child names the slot. -/
theorem d9_eval {M : Model} {m : Nat} {s : State} (hI : Inv1 M T m s)
    {cb ci : Nat} {enc_c : Built.Ent} {ce : Ent} (hcen : T.ent? cb = some enc_c)
    (hcm : ment M T cb = some ci) (hce : M.ents[ci]? = some ce)
    {xe : Var} (hxe : T.var? enc_c.exists = some xe) (hxk : xe.kind = .exists cb)
    {ov pb : Nat} {x : Var} (hx : T.var? ov = some x) (hxo : x.kind = .owner cb pb)
    {ki : Nat} {key : Key} (hki : keyIdx M T ce pb = some ki) (hkey : ce.keys[ki]? = some key)
    (hdom : x.dom = .inst pb key.optional) (t : Built.State) (bd : List Nat) :
    T.eval (enc1 M T s) t bd [] (.all cb (.not (.cmp (.slot ov (.bound 0)) .eq (.index (.param 0))))) =
      (s.rows ci).all fun r => r.ex != .present || r.owners.getD ki none != some (bd.getD 0 0) := by
  obtain ⟨-, hlen, hrows⟩ := hI cb enc_c ci ce hcen hcm hce
  simp only [TS.eval, hcen, Option.map_some, Option.getD_some]
  rw [all_range _ default (s.rows ci), hlen]
  rw [Bool.eq_iff_iff]
  simp only [List.all_eq_true, List.mem_range]
  have pw : ∀ j, j < enc_c.slots →
      (!T.present (enc1 M T s) cb j ||
        !compareOps (T.operand (enc1 M T s) t bd ([] ++ [j]) (.slot ov (.bound 0))) .eq
          (T.operand (enc1 M T s) t bd ([] ++ [j]) (.index (.param 0)))) =
      (((s.rows ci).getD j default).ex != .present ||
        ((s.rows ci).getD j default).owners.getD ki none != some (bd.getD 0 0)) := by
    intro j hj
    have hjl : j < (s.rows ci).length := hlen ▸ hj
    have hrowj : (s.rows ci).getD j default = s.row ci j := by
      simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hjl]
    rw [hrowj]
    obtain ⟨-, hol, hmand, hs, -, -⟩ := hrows _ (row_mem hjl)
    have hpres : T.present (enc1 M T s) cb j = ((s.row ci j).ex == .present) := by
      simp only [TS.present, hcen]
      rw [getV_enc1_row ⟨xe, hxe, Or.inl ⟨cb, hxk⟩⟩, getV_enc_exists hcen hcm hce hxe hxk hj hs,
        encEx_one]
    have hkl : ki < ce.keys.length := (List.getElem?_eq_some_iff.mp hkey).1
    have hown : (s.row ci j).owners.getD ki key.base = (s.row ci j).owners.getD ki none := by
      simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (hol ▸ hkl)]
    have hov : getV (enc1 M T s) ov j = encOwner key ((s.row ci j).owners.getD ki key.base) := by
      rw [getV_enc1_owner hx hxo hcen hj]
      simp [ownerAt, hcm, hce, hki, hkey]
    simp only [TS.operand, TS.slotAt, List.nil_append, List.getD_cons_zero, hov, hx,
      Option.map_some, hdom, compareOps, hpres]
    rw [slotOf_encOwner (hmand ki key hkey) pb, hown]
    simp [bne]
  constructor
  · intro h j hj
    rw [← pw j hj]; exact h j hj
  · intro h j hj
    rw [pw j hj]; exact h j hj

/-! ## The model's steps in `Core₁` -/

/-- What `Model.core1` gives, unpacked. -/
structure Core1 (M : Model) : Prop where
  splits : M.splits = []
  other : ∀ a ∈ M.acts, a.other = none
  guards : ∀ a ∈ M.acts, ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = []
  copies : ∀ a ∈ M.acts, OwnCopies a
  parents : ∀ e ∈ M.ents, (e.keys.map (·.parent)).Nodup' = true
  parentLt : ∀ e ∈ M.ents, ∀ k ∈ e.keys, k.parent < M.ents.length
  pathFree : M.pathFree = true

theorem Core1.of {M : Model} (h : M.core1 = true) : Core1 M := by
  simp only [Model.core1, Bool.and_eq_true, List.isEmpty_iff, List.all_eq_true,
    Option.isNone_iff_eq_none, beq_iff_eq] at h
  obtain ⟨⟨⟨⟨hs, hlt⟩, hp⟩, ha⟩, hpf⟩ := h
  refine ⟨hs, fun a hm => (ha a hm).1.1, fun a hm g hg rd hrd => ?_,
    fun a hm w hw c hc => ((ha a hm).2 w hw c hc).1, hp, fun e he k hk => by
      obtain ⟨i, hi⟩ := List.mem_iff_getElem?.mp he
      simpa using (hlt (e, i) (List.mem_zipIdx_iff_getElem?.mpr hi) k hk).2, hpf⟩
  simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap] at hg
  rcases hg with rfl | ⟨w, hw, c, hc, hcg⟩
  · exact (ha a hm).1.2 rd hrd
  · have := ((ha a hm).2 w hw c hc).2
    rw [hcg] at this
    simp only [Option.all_some, List.all_eq_true, Bool.and_eq_true, beq_iff_eq,
      List.isEmpty_iff] at this
    exact this rd hrd

/-- Lemma S1 of `Core₁`: a successor of `s` by action `j` replaces the row of a slot the action
binds by a row of `Act.post` read with `rowHolds`, with one of its owner choices; a delete only
where the model's delete guard holds. -/
theorem succ_core1_label {M : Model} (hc : Core1 M) {m : Nat} {s t : State} (j : Nat) :
    (∃ l, (l, t) ∈ M.succ m s ∧ l.act = j) ↔
      ∃ a, M.acts[j]? = some a ∧ ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k), t = s.put a.ent k r := by
  have hpost : ∀ a ∈ M.acts, ∀ e (k : Nat) os,
      a.post m e (M.guardHolds s a.ent k none) (M.parentVal s a.ent) os (s.row a.ent k) =
        a.post m e rowHolds (fun _ _ _ => none) os (s.row a.ent k) := by
    intro a ha e k os
    rw [post_congr (h2 := rowHolds) fun x g hg => guardHolds_row M s a.ent k x (hc.guards a ha g hg),
      post_parent_congr (hc.copies a ha)]
  constructor
  · rintro ⟨l, h, rfl⟩
    have hsa : (l, t) ∈ M.succActs m s := by
      rw [Model.succ_pathFree hc.pathFree] at h
      unfold Model.succBase at h
      rw [hc.splits] at h
      simpa using h
    rcases Model.mem_succActs hsa with ⟨a, e, k, os, r, ha, -, he, hk, hr, rfl, hdel, hos, hj⟩ |
        ⟨a, o, -, -, -, -, -, -, -, -, ha, ho, -⟩
    · rw [hpost a ha e k os] at hr
      exact ⟨a, hj, e, he, k, hk, hdel, os, hos, r, hr, rfl⟩
    · rw [hc.other a ha] at ho; cases ho
  · rintro ⟨a, hj, e, he, k, hk, hdel, os, hos, r, hr, rfl⟩
    have ha := List.mem_of_getElem? hj
    refine ⟨{ act := j, slot := k }, ?_, rfl⟩
    rw [Model.succ_pathFree hc.pathFree]
    unfold Model.succBase
    rw [hc.splits]
    simp only [List.zipIdx_nil, List.flatMap_nil, List.append_nil]
    unfold Model.succActs
    simp only [List.mem_flatMap]
    refine ⟨(a, j), List.mem_zipIdx_iff_getElem?.mpr hj, ?_⟩
    simp only [hc.other a ha, he, List.mem_flatMap]
    refine ⟨k, hk, ?_⟩
    have hok : (a.kind = .delete && !M.deleteOk s a.ent k) = false := by
      cases hkd : a.kind <;> simp_all
    simp only [hok, Bool.false_eq_true, ite_false, List.mem_flatMap, List.mem_map]
    refine ⟨os, hos, r, ?_, rfl⟩
    rw [hpost a ha e k os]
    exact hr

/-! ## From the check's Booleans -/

variable {M : Model}

/-- `mem_vars_of_ok` with `varsOk1`. -/
theorem mem_vars_of_ok1 {M : Model} (hvo : varsOk1 M T = true) (hno : namesOk T = true)
    (hEO : entsOk T = true) (hMn : (M.ents.map (·.name)).Nodup' = true)
    {bi i : Nat} {en : Built.Ent} {e : Ent} (hen : T.ent? bi = some en)
    (hm : ment M T bi = some i) (he : M.ents[i]? = some e) :
    ∀ v, OfEnt T bi v → v ≠ en.exists →
      v ∈ e.cols.filterMap fun c => colVar T bi c.name := by
  intro v ⟨x, hx, hk⟩ hne
  simp only [namesOk, Bool.and_eq_true] at hno
  obtain ⟨⟨⟨_, hcols⟩, hexs⟩, _⟩ := hno
  rcases hk with hk | ⟨n, b, hk⟩
  · -- The existence var of `bi` is `en.exists` (entsOk), and there is one (namesOk).
    exfalso
    simp only [entsOk, List.all_eq_true, Bool.and_eq_true] at hEO
    obtain ⟨hex, -⟩ := hEO (en, bi) (List.mem_zipIdx_iff_getElem?.mpr hen)
    simp only [Option.any_eq_true, beq_iff_eq] at hex
    obtain ⟨y, hy, hyk⟩ := hex
    apply hne
    refine filterMap_inj hexs hx hy (c := bi) ?_ ?_ <;> simp [hk, hyk]
  · -- The model entity of `bi` has a column `n` (varsOk), and `v` is its only var (namesOk).
    simp only [varsOk1, List.all_eq_true] at hvo
    have hv := hvo x (List.mem_of_getElem? hx)
    simp only [hk, hen, Option.bind_some, Option.map_eq_map] at hv
    cases hf : M.ents.find? (·.name == en.name) with
    | none => simp [hf] at hv
    | some e' =>
      simp only [hf, Option.map_some, Option.getD_some, List.any_eq_true, beq_iff_eq] at hv
      obtain ⟨c, hc, hcn⟩ := hv
      have he' : e' = e := by
        obtain ⟨_, _, he0, hname⟩ := ment_name hm
        have hm' := List.mem_of_find?_eq_some hf
        have hn' := List.find?_some hf
        simp only [beq_iff_eq] at hn'
        obtain ⟨j, hj, hje⟩ := List.getElem_of_mem hm'
        have hi : i < M.ents.length := (List.getElem?_eq_some_iff.mp he).1
        have : j = i := by
          apply nodup'_inj hMn (by simpa using hj) (by simpa using hi)
          simp only [List.getElem_map, hje, (List.getElem?_eq_some_iff.mp he).2]
          rw [hn']
          obtain ⟨en', e'', hen', he'', hname'⟩ := ment_name hm
          rw [hen] at hen'; cases hen'
          rw [he] at he''; cases he''
          exact hname'.symm
        subst this
        rw [List.getElem?_eq_getElem hj, hje] at he
        exact Option.some.inj he
      subst he'
      refine List.mem_filterMap.mpr ⟨c, hc, ?_⟩
      rw [hcn]
      -- `colVar` finds some column var `(bi, n)`; it is `v`.
      cases hcv : colVar T bi n with
      | none =>
        simp only [colVar, List.findSome?_eq_none_iff] at hcv
        have := hcv (x, v) (List.mem_zipIdx_iff_getElem?.mpr hx)
        simp [hk] at this
      | some w =>
        obtain ⟨y, b', hy, hyk⟩ := colVar_spec hcv
        congr 1
        refine filterMap_inj hcols hy hx (c := (bi, n)) ?_ ?_ <;> simp [hk, hyk]


/-- What `check1` says, unpacked. -/
structure Checked1 (M : Model) (T : TS) (β : Bounds) : Prop where
  core : Core1 M
  names : namesOk T = true
  onames : (T.vars.filterMap fun v => match v.kind with
    | .owner c p => some (c, p)
    | _ => none).Nodup' = true
  tnames : (T.ents.map (·.name)).Nodup' = true
  anames : (T.acts.map (·.name)).Nodup' = true
  mnames : (M.ents.map (·.name)).Nodup' = true
  ents : entsOk T = true
  ents1 : entsOk1 T = true
  vars : varsOk1 M T = true
  named : ∀ b ∈ T.acts, ∃ a ∈ M.acts, a.name = b.name
  cnames : ∀ e ∈ M.ents, (e.cols.map (·.name)).Nodup' = true
  acts : ∀ a ∈ M.acts, ∃ b, T.acts.find? (·.name == a.name) = some b ∧
    actOk1 M T β.intMax a b = true
  init : initOk1 M T β = true

/-- What the proof of a Core₁ step reads of the check: `Checked1` but the lookup of the built
action by name; every model action has some built action the check accepts. -/
structure Base1 (M : Model) (T : TS) (β : Bounds) : Prop where
  core : Core1 M
  names : namesOk T = true
  onames : (T.vars.filterMap fun v => match v.kind with
    | .owner c p => some (c, p)
    | _ => none).Nodup' = true
  tnames : (T.ents.map (·.name)).Nodup' = true
  mnames : (M.ents.map (·.name)).Nodup' = true
  ents : entsOk T = true
  ents1 : entsOk1 T = true
  vars : varsOk1 M T = true
  cnames : ∀ e ∈ M.ents, (e.cols.map (·.name)).Nodup' = true
  ok : ∀ a ∈ M.acts, ∃ b, actOk1 M T β.intMax a b = true
  init : initOk1 M T β = true

theorem Checked1.base {β : Bounds} (hc : Checked1 M T β) : Base1 M T β :=
  ⟨hc.core, hc.names, hc.onames, hc.tnames, hc.mnames, hc.ents, hc.ents1, hc.vars, hc.cnames,
    fun a ha => let ⟨b, _, h⟩ := hc.acts a ha; ⟨b, h⟩, hc.init⟩

instance {β : Bounds} : Coe (Checked1 M T β) (Base1 M T β) := ⟨Checked1.base⟩

theorem Checked1.of {β : Bounds} (h : check1 M T β = true) : Checked1 M T β := by
  simp only [check1, Bool.and_eq_true, Bool.not_eq_true', List.all_eq_true, List.any_eq_true,
    beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨⟨hc, -⟩, hn⟩, hmn⟩, he⟩, hi⟩, hv⟩, -⟩, hnamed⟩, hcn⟩, hacts⟩ := h
  have hn' := hn
  simp only [namesOk1, Bool.and_eq_true] at hn'
  have hn'' := hn'.1
  simp only [namesOk, Bool.and_eq_true] at hn''
  have he' := he
  simp only [entsOk1, Bool.and_eq_true] at he'
  refine ⟨Core1.of hc, hn'.1, hn'.2, hn''.1.1.1, hn''.2, hmn, he'.1, he, hv, hnamed, hcn,
    fun a ha => ?_, hi⟩
  have := hacts a ha
  split at this
  · exact ⟨_, by assumption, this⟩
  · cases this

/-! ## Owner choices and parent bindings -/

/-- The owners of a created row whose mandatory keys take the slots `ps`, in key order, and
whose `.optional()` keys are unlinked. -/
def fillOwners : List Key → List Nat → List (Option Nat)
  | [], _ => []
  | k :: ks, ps =>
    if k.optional then none :: fillOwners ks ps
    else match ps with
      | p :: ps' => some p :: fillOwners ks ps'
      | [] => none :: fillOwners ks []

theorem cartesian_fill (choice : Key → List Nat) :
    ∀ (keys : List Key),
      cartesian (keys.map fun k => if k.optional then [none] else (choice k).map some) =
        (cartesian ((keys.filter (!·.optional)).map choice)).map (fillOwners keys)
  | [] => by simp [cartesian, fillOwners]
  | k :: ks => by
    have ih := cartesian_fill choice ks
    cases hk : k.optional
    · simp only [List.map_cons, hk, Bool.false_eq_true, ↓reduceIte, cartesian, List.filter_cons,
        Bool.not_false, List.flatMap_map, List.map_flatMap, List.map_map, ih]
      apply flatMap_congr'
      intro p _
      apply List.map_congr_left
      intro tl _
      simp [fillOwners, hk]
    · simp only [List.map_cons, hk, ↓reduceIte, cartesian, List.filter_cons, Bool.not_true,
        Bool.false_eq_true, List.flatMap_cons, List.flatMap_nil, List.append_nil, ih, List.map_map]
      apply List.map_congr_left
      intro tl _
      simp [fillOwners, hk]

theorem bindings_cartesian (S : Built.State) :
    ∀ (ps : List Param), T.bindings S ps = cartesian (ps.map (T.candidates S))
  | [] => rfl
  | p :: ps => by
    simp only [TS.bindings, List.foldr_cons, List.map_cons, cartesian]
    rw [← bindings_cartesian S ps]
    rfl

/-- Whether an effect assigns var `w`. -/
def assignsTo (w : Nat) : Eff → Bool
  | .assign v _ _ => v == w
  | _ => false

theorem getV_setOwners_none {bd : List Nat} {k w j : Nat} :
    ∀ (os : List Eff), os.filter (assignsTo w) = [] → ∀ t : Built.State,
      getV (setOwners T bd k os t) w j = getV t w j
  | [], _, _ => rfl
  | o :: os, h, t => by
    simp only [List.filter_cons] at h
    split at h
    · simp at h
    · rename_i hno
      cases o with
      | assign v p rhs =>
        rw [setOwners_cons, getV_setOwners_none os h]
        simp only [assignsTo, beq_iff_eq, Bool.not_eq_true, decide_eq_false_iff_not] at hno
        exact getV_setV_ne (Or.inl hno)
      | _ => exact getV_setOwners_none os h t

theorem getV_setOwners_one {bd : List Nat} {k w p : Nat} {rhs : Built.Rhs} :
    ∀ (os : List Eff), os.filter (assignsTo w) = [.assign w p rhs] → ∀ t : Built.State,
      w < t.length → k < (t.getD w []).length →
      getV (setOwners T bd k os t) w k = ownerVal T bd w rhs
  | [], h, _, _, _ => by simp at h
  | o :: os, h, t, hw, hk => by
    simp only [List.filter_cons] at h
    split at h
    · rename_i hyes
      simp only [List.cons.injEq] at h
      obtain ⟨rfl, hrest⟩ := h
      rw [setOwners_cons, getV_setOwners_none os hrest]
      exact getV_setV_same hw hk
    · cases o with
      | assign v p' rhs' =>
        rename_i hno
        simp only [assignsTo, beq_iff_eq, Bool.not_eq_true, decide_eq_false_iff_not] at hno
        rw [setOwners_cons]
        apply getV_setOwners_one os h
        · simpa [setV] using hw
        · simp only [setV, List.getD_eq_getElem?_getD, List.getElem?_set_ne hno] at hk ⊢
          exact hk
      | _ => exact getV_setOwners_one os h t hw hk

theorem readsParent_core1 {M : Model} (hc : Core1 M) {a : Act} (ha : a ∈ M.acts) (ki : Nat) :
    a.readsParent ki = false := by
  simp only [Act.readsParent, Bool.or_eq_false_iff, List.any_eq_false]
  refine ⟨?_, fun w hw => ?_⟩
  · intro rd hrd
    have := (hc.guards a ha a.guard (List.mem_cons_self ..) rd hrd).1
    simp [this]
  · intro hany
    simp only [List.any_eq_true] at hany
    obtain ⟨c, hc', hcond⟩ := hany
    have hcopy := hc.copies a ha w hw c hc'
    simp only [Bool.or_eq_true] at hcond
    replace hcond : ((c.guard.map fun g => g.any (·.place == .parent ki)).getD false) = true := by
      rcases hcond with h | h
      · exact h
      · exfalso
        split at h
        · rename_i k col hcp
          rw [hcp] at hcopy
          simp [Src.isOwn] at hcopy
        · simp at h
    cases hg : c.guard with
    | none => simp [hg] at hcond
    | some g =>
      have hmem : g ∈ Act.guards a := by
        simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap]
        exact Or.inr ⟨w, hw, c, hc', hg⟩
      simp only [hg, Option.map_some, Option.getD_some, List.any_eq_true] at hcond
      obtain ⟨rd, hrd, hp⟩ := hcond
      have := (hc.guards a ha g hmem rd hrd).1
      simp [this] at hp

theorem ownerChoices_create {M : Model} (hc : Core1 M) {a : Act} (ha : a ∈ M.acts)
    (hk : a.kind = .create) (e : Ent) (s : State) :
    a.ownerChoices e s =
      (cartesian ((e.keys.filter (!·.optional)).map fun k => s.presentSlots k.parent)).map
        (fillOwners e.keys) := by
  rw [← cartesian_fill]
  simp only [Act.ownerChoices, hk, ↓reduceIte, readsParent_core1 hc ha, Bool.not_false,
    Bool.and_true]
  congr 1
  conv => rhs; rw [← List.zipIdx_map_fst 0 e.keys, List.map_map]
  rfl

theorem mapM_some {α β : Type} {f : α → Option β} :
    ∀ {l : List α} {r : List β}, l.mapM f = some r →
      ∃ h : r.length = l.length, ∀ i (hi : i < l.length), f l[i] = some (r[i]'(h ▸ hi))
  | [], r, h => by simp at h; subst h; exact ⟨rfl, fun i hi => by simp at hi⟩
  | a :: l, r, h => by
    simp only [List.mapM_cons, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def,
      Option.some.injEq] at h
    obtain ⟨b, hb, rest, hrest, rfl⟩ := h
    obtain ⟨hlen, hall⟩ := mapM_some hrest
    refine ⟨by simp [hlen], fun i hi => ?_⟩
    cases i with
    | zero => simpa using hb
    | succ i => simpa using hall i (by simpa using hi)

theorem isD9_some {g : Built.Pred} {c ov : Nat} (h : isD9 g = some (c, ov)) :
    g = .all c (.not (.cmp (.slot ov (.bound 0)) .eq (.index (.param 0)))) := by
  unfold isD9 at h
  split at h
  · cases h; rfl
  · cases h

/-- What `keyOk` says of a create. -/
theorem keyOk_create {M : Model} {a : Act} {e : Ent} {bi : Nat} {b : Built.Action}
    (h : keyOk M T a e bi b = true) (hk : a.kind = .create) :
    (b.params.zipIdx.drop 1).length = (e.keys.filter (!·.optional)).length ∧
    (∃ l : List (Nat × Nat × Nat),
      (e.keys.filter (!·.optional)).zipIdx.mapM (m := Option)
        (fun ((k, j) : Key × Nat) => (bent M T k.parent).bind fun pb =>
          (ownerVar T bi pb).map fun ov => (pb, ov, j)) = some l ∧
      (∀ x ∈ l, b.params[x.2.2 + 1]? = some ⟨x.1, .parent⟩) ∧
      (b.effects.filter (isOwnerAssign T)).filter isParamAssign =
        l.map fun (_, ov, j) => .assign ov 0 (.param (j + 1))) ∧
    (∀ u ∈ (b.effects.filter (isOwnerAssign T)).filter (!isParamAssign ·),
      ∃ v, u = .assign v 0 (.lit 0) ∧
        v ∈ (e.keys.filter (·.optional)).filterMap (fun k => (bent M T k.parent).bind (ownerVar T bi)) ∧
        ((b.effects.filter (isOwnerAssign T)).filter (!isParamAssign ·)).count u = 1) := by
  simp only [keyOk, hk, ↓reduceIte, Bool.and_eq_true, beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨hlen, hun⟩, hany⟩, -⟩, -⟩, -⟩ := h
  refine ⟨hlen, ?_, ?_⟩
  · simp only [Option.any] at hany
    split at hany
    · rename_i l hl
      simp only [Bool.and_eq_true, List.all_eq_true, beq_iff_eq] at hany
      exact ⟨l, hl, fun x hx => hany.1 x hx, hany.2⟩
    · cases hany
  · intro u hu
    simp only [List.all_eq_true] at hun
    have := hun u hu
    split at this
    · rename_i v p rhs
      simp only [Bool.and_eq_true, List.contains_eq_mem, decide_eq_true_eq, beq_iff_eq] at this
      simp only [List.mem_filter, Bool.not_eq_true'] at hu
      obtain ⟨⟨-, hown⟩, hnp⟩ := hu
      have hform : p = 0 ∧ rhs = .lit 0 := by
        unfold isOwnerAssign at hown
        unfold isParamAssign at hnp
        split at hown <;> simp_all
      obtain ⟨rfl, rfl⟩ := hform
      exact ⟨v, rfl, this.1, this.2⟩
    · cases this

theorem keyOk_other {M : Model} {a : Act} {e : Ent} {bi : Nat} {b : Built.Action}
    (h : keyOk M T a e bi b = true) (hk : a.kind ≠ .create) :
    b.params.zipIdx.drop 1 = [] ∧ b.effects.filter (isOwnerAssign T) = [] := by
  simp only [keyOk, hk, ↓reduceIte, Bool.and_eq_true, List.isEmpty_iff] at h
  exact ⟨h.1.1.1.1, h.1.1.1.2⟩

theorem ownerVar_spec {c p ov : Nat} (h : ownerVar T c p = some ov) :
    ∃ x, T.var? ov = some x ∧ x.kind = .owner c p := by
  simp only [ownerVar] at h
  obtain ⟨hi, hp, -⟩ := List.findIdx?_eq_some_iff_getElem.mp h
  exact ⟨T.vars[ov], List.getElem?_eq_getElem hi, by simpa using hp⟩

/-- Two model entities with one built entity are one. -/
theorem bent_inj {M : Model} (hMn : (M.ents.map (·.name)).Nodup' = true) {i j bi : Nat}
    (hi : bent M T i = some bi) (hj : bent M T j = some bi) : i = j := by
  have h1 := ment_of_bent hMn hi
  have h2 := ment_of_bent hMn hj
  rw [h1] at h2
  exact Option.some.inj h2

theorem filterMap_isSome_of_length {α β : Type} {f : α → Option β} :
    ∀ {l : List α}, (l.filterMap f).length = l.length → ∀ x ∈ l, (f x).isSome
  | [], _, x, hx => by simp at hx
  | y :: l, h, x, hx => by
    simp only [List.filterMap_cons] at h
    cases hy : f y with
    | none =>
      simp only [hy] at h
      have := List.length_filterMap_le f l
      simp at h; omega
    | some z =>
      simp only [hy, List.length_cons, Nat.add_right_cancel_iff] at h
      rcases List.mem_cons.mp hx with rfl | hx
      · simp [hy]
      · exact filterMap_isSome_of_length h x hx

/-- In `Core₁` the key of a child to a parent is the one `keyIdx` finds. -/
theorem keyIdx_of {M : Model} (hc : Core1 M) (hMn : (M.ents.map (·.name)).Nodup' = true)
    {e : Ent} (he : e ∈ M.ents) {ki : Nat} {key : Key} (hkey : e.keys[ki]? = some key)
    {pb : Nat} (hb : bent M T key.parent = some pb) : keyIdx M T e pb = some ki := by
  simp only [keyIdx]
  rw [List.findIdx?_eq_some_iff_getElem]
  have hki : ki < e.keys.length := (List.getElem?_eq_some_iff.mp hkey).1
  have hk : e.keys[ki] = key := (List.getElem?_eq_some_iff.mp hkey).2
  refine ⟨hki, by simp [hk, hb], fun j hj => ?_⟩
  simp only [beq_iff_eq]
  intro hjb
  have := bent_inj hMn hjb hb
  have hnd := hc.parents e he
  have : j = ki := nodup'_inj hnd (by simp; omega) (by simpa using hki) (by simp [this, hk])
  omega

/-- `initOk1` at a key of a child: its owner var and that var's domain. -/
theorem initOk1_key {M : Model} {β : Bounds} (h : initOk1 M T β = true) {i bi : Nat} {e : Ent}
    {en : Built.Ent} (he : M.ents[i]? = some e) (hb : bent M T i = some bi)
    (hen : T.ent? bi = some en) {key : Key} (hkey : key ∈ e.keys) :
    ∃ pb ov x, bent M T key.parent = some pb ∧ ownerVar T bi pb = some ov ∧
      T.var? ov = some x ∧ x.dom = .inst pb key.optional := by
  simp only [initOk1, Bool.and_eq_true, List.all_eq_true] at h
  have hi := h.2 (e, i) (List.mem_zipIdx_iff_getElem?.mpr he)
  simp only [hb, hen, Option.bind_some, Option.map_some, Bool.and_eq_true, List.all_eq_true] at hi
  have hs := hi.1.1.2 key hkey
  simp only [ownerStartOk] at hs
  split at hs
  · cases hs
  · rename_i pb hpb
    split at hs
    · cases hs
    · rename_i ov hov
      split at hs
      · cases hs
      · rename_i x hx
        simp only [Bool.and_eq_true, beq_iff_eq] at hs
        exact ⟨pb, ov, x, hpb, hov, hx, hs.1⟩

theorem ent_of_bent {M : Model} {i bi : Nat} (h : bent M T i = some bi) :
    ∃ en, T.ent? bi = some en := by
  simp only [bent, Option.bind_eq_some_iff] at h
  obtain ⟨_, _, hf⟩ := h
  obtain ⟨hlt, -, -⟩ := List.findIdx?_eq_some_iff_getElem.mp hf
  exact ⟨T.ents[bi], List.getElem?_eq_getElem hlt⟩

/-- One D9 guard of a delete, held to the model's delete guard on its key. -/
theorem d9_key {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {p bi : Nat} (hbi : bent M T p = some bi)
    {c : Ent} {ci : Nat} (hce : M.ents[ci]? = some c) {key : Key} {ki : Nat}
    (hkey : c.keys[ki]? = some key) (hpar : key.parent = p) {cb ov : Nat}
    (hcb : bent M T ci = some cb) (hov : ownerVar T cb bi = some ov) (t : Built.State)
    (bd : List Nat) :
    T.eval (enc1 M T s) t bd [] (.all cb (.not (.cmp (.slot ov (.bound 0)) .eq (.index (.param 0))))) =
      (s.rows ci).all fun r => r.ex != .present || r.owners.getD ki none != some (bd.getD 0 0) := by
  obtain ⟨enc_c, hcen⟩ := ent_of_bent hcb
  have hcm := ment_of_bent hc.mnames hcb
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hcen
  obtain ⟨x, hx, hxo⟩ := ownerVar_spec hov
  have hcmem : c ∈ M.ents := List.mem_of_getElem? hce
  have hkb : bent M T key.parent = some bi := hpar ▸ hbi
  have hki := keyIdx_of (T := T) hc.core hc.mnames hcmem hkey hkb
  obtain ⟨pb', ov', x', hpb', hov', hx', hdom⟩ :=
    initOk1_key hc.init hce hcb hcen (List.mem_of_getElem? hkey)
  rw [hkb] at hpb'; cases hpb'
  rw [hov] at hov'; cases hov'
  rw [hx] at hx'; cases hx'
  exact d9_eval hI hcen hcm hce hxe hxk hx hxo hki hkey hdom t bd

/-- The D9 guards of a built action hold on `enc1 s` iff, for a delete, the model's delete
guard holds. -/
theorem d9_iff {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} {e : Ent} {bi : Nat} {b : Built.Action}
    (hbi : bent M T a.ent = some bi) (hkey : keyOk M T a e bi b = true) (t : Built.State)
    (bd : List Nat) :
    (∀ g ∈ b.guards, (isD9 g).isSome → T.eval (enc1 M T s) t bd [] g = true) ↔
      (a.kind = .delete → M.deleteOk s a.ent (bd.getD 0 0) = true) := by
  simp only [keyOk, Bool.and_eq_true, beq_iff_eq] at hkey
  obtain ⟨⟨⟨-, hwl⟩, hgl⟩, hsame⟩ := hkey
  have hsm := sameSet_mem hsame
  by_cases hk : a.kind = .delete
  · simp only [hk, ↓reduceIte] at hwl hgl hsm
    simp only [hk, forall_const]
    constructor
    · intro hg
      simp only [Model.deleteOk, List.all_eq_true]
      intro ⟨c, ci⟩ hci
      have hce : M.ents[ci]? = some c := List.mem_zipIdx_iff_getElem?.mp hci
      intro ⟨key, ki⟩ hkm
      have hkey : c.keys[ki]? = some key := List.mem_zipIdx_iff_getElem?.mp hkm
      simp only [Bool.or_eq_true, bne_iff_ne, ne_eq, Bool.not_eq_true']
      by_cases hr : key.parent = a.ent ∧ key.restricts = true
      · right
        have hmem : ci ∈ M.ents.zipIdx.flatMap fun (c, ci) =>
            (c.keys.filter fun k => k.parent == a.ent && k.restricts).map fun _ => ci := by
          simp only [List.mem_flatMap, List.mem_map, List.mem_filter, Bool.and_eq_true, beq_iff_eq]
          exact ⟨(c, ci), hci, key, ⟨List.mem_of_getElem? hkey, hr⟩, rfl⟩
        have hsome := filterMap_isSome_of_length hwl ci hmem
        simp only [Option.isSome_iff_exists, Option.bind_eq_some_iff, Option.map_eq_some_iff] at hsome
        obtain ⟨_, cb, hcb, ov, hov, rfl⟩ := hsome
        have hw : (cb, ov) ∈ (M.ents.zipIdx.flatMap fun (c, ci) =>
            (c.keys.filter fun k => k.parent == a.ent && k.restricts).map fun _ => ci).filterMap
              fun ci => (bent M T ci).bind fun cb => (ownerVar T cb bi).map (cb, ·) := by
          refine List.mem_filterMap.mpr ⟨ci, hmem, ?_⟩
          simp [hcb, hov]
        have hgot := (hsm _).mpr hw
        obtain ⟨g, hgm, hgd⟩ := List.mem_filterMap.mp hgot
        have hev := hg g hgm (by simp [hgd])
        rw [isD9_some hgd, d9_key hc hI hbi hce hkey hr.1 hcb hov t bd] at hev
        exact hev
      · left
        by_cases hp : key.parent = a.ent
        · right; simpa [hp] using hr
        · left; exact hp
    · intro hdel g hgm hsome
      obtain ⟨⟨cb, ov⟩, hgd⟩ := Option.isSome_iff_exists.mp hsome
      have hgot : (cb, ov) ∈ b.guards.filterMap isD9 := List.mem_filterMap.mpr ⟨g, hgm, hgd⟩
      have hw := (hsm _).mp hgot
      obtain ⟨ci, hci, hf⟩ := List.mem_filterMap.mp hw
      simp only [Option.bind_eq_some_iff, Option.map_eq_some_iff, Prod.mk.injEq] at hf
      obtain ⟨cb', hcb, ov', hov, rfl, rfl⟩ := hf
      simp only [List.mem_flatMap, List.mem_map, List.mem_filter, Bool.and_eq_true, beq_iff_eq] at hci
      obtain ⟨⟨c, ci'⟩, hcim, key, ⟨hkm, hpar, hres⟩, rfl⟩ := hci
      have hce : M.ents[ci']? = some c := List.mem_zipIdx_iff_getElem?.mp hcim
      obtain ⟨ki, hkey⟩ := List.mem_iff_getElem?.mp hkm
      rw [isD9_some hgd, d9_key hc hI hbi hce hkey hpar hcb hov t bd]
      simp only [Model.deleteOk, List.all_eq_true] at hdel
      have := hdel (c, ci') hcim (key, ki) (List.mem_zipIdx_iff_getElem?.mpr hkey)
      simp only [hpar, bne_self_eq_false, hres, Bool.not_true, Bool.false_or] at this
      exact this
  · simp only [hk, ↓reduceIte, List.filterMap_nil, List.length_nil] at hwl hgl hsm
    simp only [hk, iff_true, false_implies]
    intro g hgm hsome
    have : (b.guards.filterMap isD9) = [] := List.eq_nil_of_length_eq_zero hgl
    obtain ⟨y, hy⟩ := Option.isSome_iff_exists.mp hsome
    have hmem : y ∈ b.guards.filterMap isD9 := List.mem_filterMap.mpr ⟨g, hgm, hy⟩
    rw [this] at hmem
    simp at hmem

/-! ## The encoding reads a row's existence and values only -/

theorem encRow_ev {bi : Nat} {e : Ent} {x y : Row} (h1 : x.ex = y.ex) (h2 : x.vals = y.vals) :
    encRow T bi e x = encRow T bi e y := by
  simp [encRow, h1, h2]

theorem enc_ev {M : Model} {s s' : State}
    (h : ∀ i j, (s.row i j).ex = (s'.row i j).ex ∧ (s.row i j).vals = (s'.row i j).vals) :
    enc M T s = enc M T s' := by
  unfold enc
  apply List.map_congr_left
  intro ⟨x, v⟩ _
  simp only
  split
  · split
    · apply List.map_congr_left
      intro j _
      have hrow : ∀ bi i e, encRow T bi e (s.row i j) = encRow T bi e (s'.row i j) :=
        fun bi i e => encRow_ev (h i j).1 (h i j).2
      simp only [hrow]
    · rfl
  · rfl

/-- `s` with slot `(i, k)` replaced by two rows of one existence and values reads alike. -/
theorem put_ev (s : State) (i k : Nat) {r r' : Row} (h1 : r.ex = r'.ex) (h2 : r.vals = r'.vals) :
    ∀ i' j, ((s.put i k r).row i' j).ex = ((s.put i k r').row i' j).ex ∧
      ((s.put i k r).row i' j).vals = ((s.put i k r').row i' j).vals := by
  intro i' j
  by_cases hij : i' = i ∧ j = k
  · obtain ⟨rfl, rfl⟩ := hij
    by_cases hlt : i' < s.length ∧ j < (s.rows i').length
    · rw [State.row_put_same s i' j r hlt.1 hlt.2, State.row_put_same s i' j r' hlt.1 hlt.2]
      exact ⟨h1, h2⟩
    · -- out of range: both reads see the same thing
      unfold State.put State.row State.rows
      by_cases hi : i' < s.length
      · have hj : ¬ j < (s.getD i' []).length := by
          intro hj; exact hlt ⟨hi, by simpa [State.rows] using hj⟩
        have hj' : ¬ j < s[i'].length := by
          simpa [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hi] using hj
        simp [List.getD_eq_getElem?_getD, List.getElem?_set, hi, hj']
      · simp [List.getD_eq_getElem?_getD, List.getElem?_set, Nat.le_of_not_lt hi]
  · rw [State.row_put_other s i k i' j r (by omega), State.row_put_other s i k i' j r' (by omega)]
    exact ⟨rfl, rfl⟩

/-! ## Owner columns after a step -/

theorem getV_setOwners_slot {bd : List Nat} {k v j : Nat} (hj : j ≠ k) :
    ∀ (os : List Eff) (t : Built.State), getV (setOwners T bd k os t) v j = getV t v j
  | [], _ => rfl
  | o :: os, t => by
    cases o with
    | assign w p rhs =>
      rw [setOwners_cons, getV_setOwners_slot hj os]
      exact getV_setV_ne (Or.inr (Ne.symm hj))
    | _ => exact getV_setOwners_slot hj os t

theorem setOwners_length {bd : List Nat} {k : Nat} :
    ∀ (os : List Eff) (t : Built.State), (setOwners T bd k os t).length = t.length
  | [], _ => rfl
  | o :: os, t => by
    cases o with
    | assign w p rhs => rw [setOwners_cons, setOwners_length os]; simp [setV]
    | _ => exact setOwners_length os t

theorem setOwners_inner {bd : List Nat} {k : Nat} (v : Nat) :
    ∀ (os : List Eff) (t : Built.State),
      ((setOwners T bd k os t).getD v []).length = (t.getD v []).length
  | [], _ => rfl
  | o :: os, t => by
    cases o with
    | assign w p rhs =>
      rw [setOwners_cons, setOwners_inner v os]
      simp only [setV, List.getD_eq_getElem?_getD, List.getElem?_set]
      split
      · rename_i hwv
        subst hwv
        split
        · rename_i hlt
          simp [List.getElem?_eq_getElem hlt]
        · rename_i hlt
          simp [List.getElem?_eq_none (Nat.le_of_not_lt hlt)]
      · rfl
    | _ => exact setOwners_inner v os t

theorem ownerCols_length {M : Model} (s s' : State) (v : Nat) (col : List Nat) :
    (ownerCols M T s v col).length = (ownerCols M T s' v col).length := by
  simp only [ownerCols]
  split
  · split
    · split <;> simp
    · rfl
  · rfl

theorem ownerAt_put_other {M : Model} (hn : (T.ents.map (·.name)).Nodup' = true) {s : State}
    {i k bi c p j : Nat} {r : Row} (hm : ment M T bi = some i) (h : c ≠ bi ∨ j ≠ k) :
    ownerAt M T (s.put i k r) c p j = ownerAt M T s c p j := by
  simp only [ownerAt]
  cases hc : ment M T c with
  | none => rfl
  | some i' =>
    simp only [Option.bind_some]
    have hrow : (s.put i k r).row i' j = s.row i' j := by
      apply State.row_put_other
      rcases h with h | h
      · left; intro hi; subst hi; exact h (ment_inj hn hc hm)
      · right; exact h
    rw [hrow]

theorem ownerAt_put_same {M : Model} {s : State} {i k bi p ki : Nat} {e : Ent} {key : Key}
    {r : Row} (hm : ment M T bi = some i) (he : M.ents[i]? = some e)
    (hki : keyIdx M T e p = some ki) (hkey : e.keys[ki]? = some key) (hi : i < s.length)
    (hk : k < (s.rows i).length) :
    ownerAt M T (s.put i k r) bi p k = some (encOwner key (r.owners.getD ki key.base)) := by
  simp [ownerAt, hm, he, hki, hkey, State.row_put_same s i k r hi hk]

/-- After a step on slot `k` of built entity `bi` (model `i`), the owner assignments over the
pre-state's owner columns are the post-state's owner columns, given what they write at `k`. -/
theorem fin_owner {M : Model} (hn : (T.ents.map (·.name)).Nodup' = true) {s s' : State}
    {i k bi : Nat} {r : Row} (hm : ment M T bi = some i) (hs' : s' = s.put i k r)
    (hks : ∀ en, T.ent? bi = some en → k < en.slots) {bd : List Nat} {O : List Eff}
    (htgt : ∀ o ∈ O, ∃ w p rhs, o = .assign w p rhs ∧ ∃ x pb, T.var? w = some x ∧ x.kind = .owner bi pb)
    (X : Built.State) (hX : X.length = T.vars.length)
    (hsame : ∀ v x pb, T.var? v = some x → x.kind = .owner bi pb →
      getV (setOwners T bd k O (zmap (ownerCols M T s) X)) v k = (ownerAt M T s' bi pb k).getD x.base) :
    setOwners T bd k O (zmap (ownerCols M T s) X) = zmap (ownerCols M T s') X := by
  subst hs'
  apply state_ext
  · rw [setOwners_length, zmap_length, zmap_length]
  · intro v
    rw [setOwners_inner]
    by_cases hv : v < X.length
    · rw [zmap_getD _ _ hv, zmap_getD _ _ hv, ownerCols_length]
    · have h1 : ¬ v < (zmap (ownerCols M T s) X).length := by rw [zmap_length]; exact hv
      have h2 : ¬ v < (zmap (ownerCols M T (s.put i k r)) X).length := by rw [zmap_length]; exact hv
      simp [List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt h1),
        List.getElem?_eq_none (Nat.le_of_not_lt h2)]
  · intro v j
    -- Whether `O` names `v` at all.
    have hnot : (∀ x pb, T.var? v = some x → x.kind ≠ .owner bi pb) → O.filter (assignsTo v) = [] := by
      intro hno
      apply List.filter_eq_nil_iff.mpr
      intro o ho
      obtain ⟨w, p, rhs, rfl, x, pb, hx, hk⟩ := htgt o ho
      simp only [assignsTo, beq_iff_eq]
      intro hwv
      subst hwv
      exact hno x pb hx hk
    by_cases hvl : v < X.length
    · cases hx : T.var? v with
      | none =>
        rw [getV_setOwners_none O (hnot fun x pb h => by simp [hx] at h)]
        simp only [getV]
        rw [zmap_getD _ _ hvl, zmap_getD _ _ hvl]
        simp [ownerCols, hx]
      | some x =>
        cases hk : x.kind with
        | owner c p =>
          by_cases hcj : c = bi ∧ j = k
          · obtain ⟨rfl, rfl⟩ := hcj
            rw [hsame v x p hx hk]
            simp only [getV]
            rw [zmap_getD _ _ hvl]
            simp only [ownerCols, hx, hk]
            cases hen : T.ent? c with
            | none => simp [ment, hen] at hm
            | some en =>
              simp [List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_range (hks en hen)]
          · have hor : c ≠ bi ∨ j ≠ k := by
              by_cases hc : c = bi
              · right; intro hj; exact hcj ⟨hc, hj⟩
              · left; exact hc
            have hleft : getV (setOwners T bd k O (zmap (ownerCols M T s) X)) v j =
                getV (zmap (ownerCols M T s) X) v j := by
              rcases hor with hc | hj
              · apply getV_setOwners_none
                apply hnot
                intro x' pb hx' hk'
                rw [hx] at hx'; cases hx'
                rw [hk] at hk'; cases hk'
                exact hc rfl
              · exact getV_setOwners_slot hj O _
            rw [hleft]
            simp only [getV]
            rw [zmap_getD _ _ hvl, zmap_getD _ _ hvl]
            simp only [ownerCols, hx, hk]
            cases T.ent? c with
            | none => rfl
            | some en =>
              simp only [List.getD_eq_getElem?_getD, List.getElem?_map]
              by_cases hjs : j < en.slots
              · rw [List.getElem?_range hjs]
                simp only [Option.map_some, Option.getD_some, ownerAt_put_other hn hm hor]
              · rw [List.getElem?_eq_none (by simpa using Nat.le_of_not_lt hjs)]; rfl
        | _ =>
          rw [getV_setOwners_none O (hnot fun x' pb h hk' => by
            rw [hx] at h; cases h; rw [hk] at hk'; cases hk')]
          simp only [getV]
          rw [zmap_getD _ _ hvl, zmap_getD _ _ hvl]
          simp [ownerCols, hx, hk]
    · -- Past the vars: nothing is written there.
      have h1 : ¬ v < (setOwners T bd k O (zmap (ownerCols M T s) X)).length := by
        rw [setOwners_length, zmap_length]; exact hvl
      have h2 : ¬ v < (zmap (ownerCols M T (s.put i k r)) X).length := by
        rw [zmap_length]; exact hvl
      simp [getV, List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt h1),
        List.getElem?_eq_none (Nat.le_of_not_lt h2)]

/-! ## Ranks of mandatory keys -/

/-- How many mandatory keys come before key `ki`. -/
def rank (keys : List Key) (ki : Nat) : Nat := ((keys.take ki).filter (!·.optional)).length

theorem fillOwners_length : ∀ (keys : List Key) (ps : List Nat),
    (fillOwners keys ps).length = keys.length
  | [], _ => rfl
  | k :: ks, ps => by
    simp only [fillOwners]
    split
    · simp [fillOwners_length ks ps]
    · cases ps <;> simp [fillOwners_length]

theorem fill_getD_mand :
    ∀ (keys : List Key) (ps : List Nat) (ki : Nat) (key : Key), keys[ki]? = some key →
      key.optional = false → ps.length = (keys.filter (!·.optional)).length →
      (fillOwners keys ps).getD ki none = ps[rank keys ki]?
  | [], _, ki, _, h, _, _ => by simp at h
  | k :: ks, ps, 0, key, h, hm, hl => by
    simp only [List.getElem?_cons_zero, Option.some.injEq] at h
    subst h
    simp only [fillOwners, hm, Bool.false_eq_true, ↓reduceIte, rank, List.take_zero,
      List.filter_nil, List.length_nil]
    cases ps with
    | nil => simp [List.filter_cons, hm] at hl
    | cons p ps => simp
  | k :: ks, ps, ki + 1, key, h, hm, hl => by
    simp only [List.getElem?_cons_succ] at h
    cases hk : k.optional
    · cases ps with
      | nil => simp [List.filter_cons, hk] at hl
      | cons p ps =>
        simp only [List.filter_cons, hk, Bool.not_false, ↓reduceIte, List.length_cons,
          Nat.add_right_cancel_iff] at hl
        simp only [fillOwners, hk, Bool.false_eq_true, ↓reduceIte, List.getD_cons_succ]
        rw [fill_getD_mand ks ps ki key h hm hl]
        simp [rank, List.take_succ_cons, List.filter_cons, hk]
    · simp only [List.filter_cons, hk, Bool.not_true, Bool.false_eq_true, ↓reduceIte] at hl
      simp only [fillOwners, hk, ↓reduceIte, List.getD_cons_succ]
      rw [fill_getD_mand ks ps ki key h hm hl]
      simp [rank, List.take_succ_cons, List.filter_cons, hk]

theorem fill_getD_opt :
    ∀ (keys : List Key) (ps : List Nat) (ki : Nat) (key : Key), keys[ki]? = some key →
      key.optional = true → (fillOwners keys ps).getD ki none = none
  | [], _, ki, _, h, _ => by simp at h
  | k :: ks, ps, 0, key, h, ho => by
    simp only [List.getElem?_cons_zero, Option.some.injEq] at h
    subst h
    simp [fillOwners, ho]
  | k :: ks, ps, ki + 1, key, h, ho => by
    simp only [List.getElem?_cons_succ] at h
    cases hk : k.optional
    · cases ps with
      | nil => simp only [fillOwners, hk, Bool.false_eq_true, ↓reduceIte, List.getD_cons_succ]; exact fill_getD_opt ks [] ki key h ho
      | cons p ps => simp only [fillOwners, hk, Bool.false_eq_true, ↓reduceIte, List.getD_cons_succ]; exact fill_getD_opt ks ps ki key h ho
    · simp only [fillOwners, hk, ↓reduceIte, List.getD_cons_succ]
      exact fill_getD_opt ks ps ki key h ho

theorem mand_rank :
    ∀ (keys : List Key) (ki : Nat) (key : Key), keys[ki]? = some key → key.optional = false →
      (keys.filter (!·.optional))[rank keys ki]? = some key
  | [], ki, _, h, _ => by simp at h
  | k :: ks, 0, key, h, hm => by
    simp only [List.getElem?_cons_zero, Option.some.injEq] at h
    subst h
    simp [rank, List.filter_cons, hm]
  | k :: ks, ki + 1, key, h, hm => by
    simp only [List.getElem?_cons_succ] at h
    have ih := mand_rank ks ki key h hm
    cases hk : k.optional
    · simp [rank, List.take_succ_cons, List.filter_cons, hk] at ih ⊢
      simpa [rank] using ih
    · simp [rank, List.take_succ_cons, List.filter_cons, hk] at ih ⊢
      simpa [rank] using ih

/-! ## Owner vars and keys are one per parent -/

/-- One owner var per (child, parent). -/
theorem ownerVar_unique {M : Model} {β : Bounds} (hc : Base1 M T β) {c p w v : Nat} {x : Var}
    (hw : ownerVar T c p = some w) (hx : T.var? v = some x) (hk : x.kind = .owner c p) : v = w := by
  obtain ⟨y, hy, hyk⟩ := ownerVar_spec hw
  exact filterMap_inj hc.onames hx hy (c := (c, p)) (by simp [hk]) (by simp [hyk])

/-- One key per parent: two keys of an entity whose parents have one built entity are one. -/
theorem key_unique {M : Model} {β : Bounds} (hc : Base1 M T β) {e : Ent} (he : e ∈ M.ents)
    {ki kj : Nat} {k1 k2 : Key} (h1 : e.keys[ki]? = some k1) (h2 : e.keys[kj]? = some k2)
    {pb : Nat} (hb1 : bent M T k1.parent = some pb) (hb2 : bent M T k2.parent = some pb) :
    ki = kj := by
  have := bent_inj hc.mnames hb1 hb2
  have hl1 : ki < e.keys.length := (List.getElem?_eq_some_iff.mp h1).1
  have hl2 : kj < e.keys.length := (List.getElem?_eq_some_iff.mp h2).1
  apply nodup'_inj (hc.core.parents e he) (by simpa using hl1) (by simpa using hl2)
  simp [(List.getElem?_eq_some_iff.mp h1).2, (List.getElem?_eq_some_iff.mp h2).2, this]

theorem keyIdx_spec {M : Model} {e : Ent} {pb ki : Nat} (h : keyIdx M T e pb = some ki) :
    ∃ key, e.keys[ki]? = some key ∧ bent M T key.parent = some pb := by
  simp only [keyIdx] at h
  obtain ⟨hlt, hp, -⟩ := List.findIdx?_eq_some_iff_getElem.mp h
  exact ⟨e.keys[ki], List.getElem?_eq_getElem hlt, by simpa using hp⟩

theorem keyIdx_none {M : Model} {e : Ent} {pb : Nat} (h : keyIdx M T e pb = none)
    {key : Key} (hk : key ∈ e.keys) : bent M T key.parent ≠ some pb := by
  simp only [keyIdx, List.findIdx?_eq_none_iff, beq_iff_eq] at h
  simpa using h key hk

theorem getV_zmap_owner {M : Model} {s : State} {X : Built.State} {v c p j : Nat} {x : Var}
    {en : Built.Ent} (hx : T.var? v = some x) (hk : x.kind = .owner c p)
    (hen : T.ent? c = some en) (hj : j < en.slots) (hv : v < X.length) :
    getV (zmap (ownerCols M T s) X) v j = (ownerAt M T s c p j).getD x.base := by
  simp only [getV]
  rw [zmap_getD _ _ hv]
  simp [ownerCols, hx, hk, hen, List.getD_eq_getElem?_getD, List.getElem?_range hj]

theorem ownerAt_put_owners {M : Model} {s : State} {i k c p j : Nat} {r : Row}
    (hi : i < s.length) (hk : k < (s.rows i).length) (hr : r.owners = (s.row i k).owners) :
    ownerAt M T (s.put i k r) c p j = ownerAt M T s c p j := by
  simp only [ownerAt]
  cases hc : ment M T c with
  | none => rfl
  | some i' =>
    simp only [Option.bind_some]
    have : ((s.put i k r).row i' j).owners = (s.row i' j).owners := by
      by_cases hij : i' = i ∧ j = k
      · obtain ⟨rfl, rfl⟩ := hij
        rw [State.row_put_same s i' j r hi hk, hr]
      · rw [State.row_put_other s i k i' j r (by omega)]
    rw [this]

theorem filter_single {α : Type} {P : α → Bool} :
    ∀ {L : List α} {j : Nat} (hj : j < L.length), (∀ j' (h : j' < L.length), P L[j'] = true ↔ j' = j) →
      L.filter P = [L[j]]
  | [], j, hj, _ => by simp at hj
  | a :: L, 0, _, h => by
    have h0 : P a = true := (h 0 (by simp)).mpr rfl
    have hrest : L.filter P = [] := by
      apply List.filter_eq_nil_iff.mpr
      intro x hx hpx
      obtain ⟨j', hj', rfl⟩ := List.getElem_of_mem hx
      have := (h (j' + 1) (by simp; omega)).mp (by simpa using hpx)
      omega
    simp [List.filter_cons, h0, hrest]
  | a :: L, j + 1, hj, h => by
    have ha : P a = false := by
      cases hp : P a
      · rfl
      · have := (h 0 (by simp)).mp (by simpa using hp); omega
    have ih := filter_single (L := L) (j := j) (by simpa using hj) (fun j' h' => by
      have := h (j' + 1) (by simp; omega)
      simp only [List.getElem_cons_succ] at this
      constructor
      · intro hp; have := this.mp hp; omega
      · intro hj'; subst hj'; exact this.mpr rfl)
    simp [List.filter_cons, ha, ih]

theorem nodup'_filter_map {α β : Type} [BEq β] [LawfulBEq β] (f : α → β) (p : α → Bool) :
    ∀ {l : List α}, (l.map f).Nodup' = true → ((l.filter p).map f).Nodup' = true
  | [], _ => rfl
  | a :: l, h => by
    simp only [List.map_cons, List.Nodup', Bool.and_eq_true, Bool.not_eq_true',
      List.contains_eq_mem, decide_eq_false_iff_not] at h
    simp only [List.filter_cons]
    split
    · simp only [List.map_cons, List.Nodup', Bool.and_eq_true, Bool.not_eq_true',
        List.contains_eq_mem, decide_eq_false_iff_not]
      refine ⟨fun hm => h.1 ?_, nodup'_filter_map f p h.2⟩
      obtain ⟨x, hx, hfx⟩ := List.mem_map.mp hm
      exact List.mem_map.mpr ⟨x, (List.mem_filter.mp hx).1, hfx⟩
    · exact nodup'_filter_map f p h.2

/-- On a create, the owner var of each key holds at the step's slot, after the owner
assignments, the encoded owner `fillOwners` gives the created row. -/
theorem owner_slot_create {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} (hkind : a.kind = .create) {e : Ent} {bi : Nat}
    {en : Built.Ent} {b : Built.Action} (he : M.ents[a.ent]? = some e)
    (hbi : bent M T a.ent = some bi) (hen : T.ent? bi = some en)
    (hkey : keyOk M T a e bi b = true) {k : Nat} (hk : k ∈ a.slots s) {ps : List Nat}
    (hps : ps.length = (e.keys.filter (!·.optional)).length) {r : Row}
    (hr : r.owners = fillOwners e.keys ps) (X : Built.State) (hX : X.length = T.vars.length)
    {v pb : Nat} {x : Var} (hx : T.var? v = some x) (hxk : x.kind = .owner bi pb) :
    getV (setOwners T (k :: ps) k (b.effects.filter (isOwnerAssign T)) (zmap (ownerCols M T s) X)) v k =
      (ownerAt M T (s.put a.ent k r) bi pb k).getD x.base := by
  have hm := ment_of_bent hc.mnames hbi
  have hemem : e ∈ M.ents := List.mem_of_getElem? he
  obtain ⟨hlt, hlen, hrows⟩ := hI bi en a.ent e hen hm he
  obtain ⟨hkl, hkex⟩ := Act.ex_of_mem_slots hk
  rw [hkind, if_pos rfl] at hkex
  obtain ⟨-, hol, -, -, -, -, habs⟩ := hrows _ (row_mem hkl)
  have hks : k < en.slots := hlen ▸ hkl
  have hv : v < (zmap (ownerCols M T s) X).length := by
    rw [zmap_length, hX]; exact (List.getElem?_eq_some_iff.mp hx).1
  have hvX : v < X.length := by rw [zmap_length] at hv; exact hv
  have hbase := getV_zmap_owner (M := M) (s := s) hx hxk hen hks hvX
  obtain ⟨-, ⟨l, hl, -, hass⟩, hun⟩ := keyOk_create hkey hkind
  obtain ⟨hll, hlj⟩ := mapM_some hl
  -- Facts on the param assignments: the `j`-th assigns the owner var of the `j`-th mandatory key.
  have hlj' : ∀ j (hj : j < (e.keys.filter (!·.optional)).length),
      ∃ pbj ovj, bent M T (e.keys.filter (!·.optional))[j].parent = some pbj ∧
        ownerVar T bi pbj = some ovj ∧ l[j]'(by simpa [hll] using hj) = (pbj, ovj, j) := by
    intro j hj
    have := hlj j (by simpa using hj)
    simp only [List.getElem_zipIdx, Option.bind_eq_some_iff, Option.map_eq_some_iff] at this
    obtain ⟨pbj, hpbj, ovj, hovj, heq⟩ := this
    exact ⟨pbj, ovj, by simpa using hpbj, hovj, by simpa using heq.symm⟩
  -- Every param assignment is the `j`-th one.
  have hparam : ∀ o ∈ b.effects.filter (isOwnerAssign T), isParamAssign o = true →
      ∃ j, ∃ hj : j < (e.keys.filter (!·.optional)).length, ∃ pbj ovj,
        bent M T (e.keys.filter (!·.optional))[j].parent = some pbj ∧ ownerVar T bi pbj = some ovj ∧
        o = .assign ovj 0 (.param (j + 1)) := by
    intro o ho hp
    have : o ∈ (b.effects.filter (isOwnerAssign T)).filter isParamAssign := List.mem_filter.mpr ⟨ho, hp⟩
    rw [hass] at this
    obtain ⟨⟨pb', ov', jj⟩, hm', rfl⟩ := List.mem_map.mp this
    obtain ⟨j', hj', hj'e⟩ := List.getElem_of_mem hm'
    have hj'm : j' < (e.keys.filter (!·.optional)).length := by simpa [hll] using hj'
    obtain ⟨pbj, ovj, hpbj, hovj, hlj⟩ := hlj' j' hj'm
    rw [hj'e] at hlj
    simp only [Prod.mk.injEq] at hlj
    obtain ⟨-, h2, h3⟩ := hlj
    exact ⟨j', hj'm, pbj, ovj, hpbj, hovj, by rw [h2, h3]⟩
  -- Every other owner assignment unlinks an `.optional()` key, once.
  have hunl : ∀ o ∈ b.effects.filter (isOwnerAssign T), isParamAssign o = false →
      ∃ v', o = .assign v' 0 (.lit 0) ∧ ∃ okey ∈ e.keys, okey.optional = true ∧
        ∃ opb, bent M T okey.parent = some opb ∧ ownerVar T bi opb = some v' := by
    intro o ho hp
    have hu := hun o (List.mem_filter.mpr ⟨ho, by simp [hp]⟩)
    obtain ⟨v', rfl, hv', -⟩ := hu
    simp only [List.mem_filterMap, List.mem_filter, Option.bind_eq_some_iff] at hv'
    obtain ⟨okey, ⟨hokm, hoo⟩, opb, hopb, hov'⟩ := hv'
    exact ⟨v', rfl, okey, hokm, hoo, opb, hopb, hov'⟩
  have hmand_mem : ∀ j (hj : j < (e.keys.filter (!·.optional)).length),
      (e.keys.filter (!·.optional))[j] ∈ e.keys ∧ (e.keys.filter (!·.optional))[j].optional = false := by
    intro j hj
    have := List.getElem_mem hj
    simp only [List.mem_filter, Bool.not_eq_true'] at this
    exact this
  cases hki : keyIdx M T e pb with
  | none =>
    have hnone : (b.effects.filter (isOwnerAssign T)).filter (assignsTo v) = [] := by
      apply List.filter_eq_nil_iff.mpr
      intro o ho hav
      cases hp : isParamAssign o
      · obtain ⟨v', rfl, okey, hokm, -, opb, hopb, hov'⟩ := hunl o ho hp
        simp only [assignsTo, beq_iff_eq] at hav
        subst hav
        obtain ⟨y, hy, hyk⟩ := ownerVar_spec hov'
        rw [hx] at hy; cases hy
        rw [hxk] at hyk; cases hyk
        exact keyIdx_none hki hokm hopb
      · obtain ⟨j, hj, pbj, ovj, hpbj, hovj, rfl⟩ := hparam o ho hp
        simp only [assignsTo, beq_iff_eq] at hav
        subst hav
        obtain ⟨y, hy, hyk⟩ := ownerVar_spec hovj
        rw [hx] at hy; cases hy
        rw [hxk] at hyk; cases hyk
        exact keyIdx_none hki (hmand_mem j hj).1 hpbj
    rw [getV_setOwners_none _ hnone, hbase]
    simp [ownerAt, hm, he, hki]
  | some ki =>
    obtain ⟨key, hkeyk, hbk⟩ := keyIdx_spec hki
    have hrhs := ownerAt_put_same (M := M) (T := T) (r := r) hm he hki hkeyk hlt hkl
    have hkil : ki < e.keys.length := (List.getElem?_eq_some_iff.mp hkeyk).1
    have hfl : (fillOwners e.keys ps).length = e.keys.length := fillOwners_length _ _
    have hgetD : r.owners.getD ki key.base = r.owners.getD ki none := by
      simp [hr, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (hfl ▸ hkil)]
    rw [hrhs, hgetD, hr]
    simp only [Option.getD_some]
    -- The owner var's domain.
    obtain ⟨pb', ov', x', hpb', hov', hx', hdom⟩ :=
      initOk1_key hc.init he hbi hen (List.mem_of_getElem? hkeyk)
    rw [hbk] at hpb'; cases hpb'
    have hvo := ownerVar_unique hc hov' hx hxk
    subst hvo
    rw [hx] at hx'; cases hx'
    have hinner : k < ((zmap (ownerCols M T s) X).getD v []).length := by
      rw [zmap_getD _ _ hvX]
      simp [ownerCols, hx, hxk, hen, hks]
    -- A param assignment to `v` is that of `key`, mandatory.
    have hpv : ∀ o ∈ b.effects.filter (isOwnerAssign T), isParamAssign o = true →
        assignsTo v o = true → ∃ j, ∃ hj : j < (e.keys.filter (!·.optional)).length,
          (e.keys.filter (!·.optional))[j] = key ∧ o = .assign v 0 (.param (j + 1)) := by
      intro o ho hp hav
      obtain ⟨j, hj, pbj, ovj, hpbj, hovj, rfl⟩ := hparam o ho hp
      simp only [assignsTo, beq_iff_eq] at hav
      subst hav
      obtain ⟨y, hy, hyk⟩ := ownerVar_spec hovj
      rw [hx] at hy; cases hy
      rw [hxk] at hyk; cases hyk
      obtain ⟨idx, hidx⟩ := List.mem_iff_getElem?.mp (hmand_mem j hj).1
      have := key_unique hc hemem hidx hkeyk hpbj hbk
      subst this
      rw [hkeyk] at hidx
      exact ⟨j, hj, (Option.some.inj hidx).symm, rfl⟩
    -- An unlinking assignment to `v` is that of `key`, optional.
    have huv : ∀ o ∈ b.effects.filter (isOwnerAssign T), isParamAssign o = false →
        assignsTo v o = true → key.optional = true ∧ o = .assign v 0 (.lit 0) := by
      intro o ho hp hav
      obtain ⟨v', rfl, okey, hokm, hoo, opb, hopb, hov⟩ := hunl o ho hp
      simp only [assignsTo, beq_iff_eq] at hav
      subst hav
      obtain ⟨y, hy, hyk⟩ := ownerVar_spec hov
      rw [hx] at hy; cases hy
      rw [hxk] at hyk; cases hyk
      obtain ⟨idx, hidx⟩ := List.mem_iff_getElem?.mp hokm
      have := key_unique hc hemem hidx hkeyk hopb hbk
      subst this
      rw [hkeyk] at hidx
      cases hidx
      exact ⟨hoo, rfl⟩
    cases hopt : key.optional
    · -- Mandatory: assigned from its param.
      have hmj := mand_rank e.keys ki key hkeyk hopt
      have hj : rank e.keys ki < (e.keys.filter (!·.optional)).length :=
        (List.getElem?_eq_some_iff.mp hmj).1
      have hmjk : (e.keys.filter (!·.optional))[rank e.keys ki] = key :=
        (List.getElem?_eq_some_iff.mp hmj).2
      have hfilt : (b.effects.filter (isOwnerAssign T)).filter (assignsTo v) =
          [.assign v 0 (.param (rank e.keys ki + 1))] := by
        have hcongr : (b.effects.filter (isOwnerAssign T)).filter (assignsTo v) =
            ((b.effects.filter (isOwnerAssign T)).filter isParamAssign).filter (assignsTo v) := by
          simp only [List.filter_filter]
          apply List.filter_congr
          intro o ho
          cases hav : assignsTo v o <;> cases hown : isOwnerAssign T o <;> simp
          cases hp : isParamAssign o
          · have := (huv o (List.mem_filter.mpr ⟨ho, hown⟩) hp hav).1
            rw [hopt] at this; cases this
          · rfl
        rw [hcongr, hass]
        have hjl : rank e.keys ki < (l.map fun (x : Nat × Nat × Nat) =>
            Eff.assign x.2.1 0 (.param (x.2.2 + 1))).length := by simpa [hll] using hj
        rw [filter_single hjl]
        · obtain ⟨pbj, ovj, hpbj, hovj, hlj⟩ := hlj' _ hj
          rw [hmjk, hbk] at hpbj; cases hpbj
          rw [hov'] at hovj; cases hovj
          simp [hlj]
        · intro j' hj'
          have hj'm : j' < (e.keys.filter (!·.optional)).length := by simpa [hll] using hj'
          obtain ⟨pbj, ovj, hpbj, hovj, hlj⟩ := hlj' j' hj'm
          simp only [List.getElem_map, hlj, assignsTo, beq_iff_eq]
          constructor
          · intro heq
            subst heq
            obtain ⟨y, hy, hyk⟩ := ownerVar_spec hovj
            rw [hx] at hy; cases hy
            rw [hxk] at hyk; cases hyk
            have hpar : (e.keys.filter (!·.optional))[j'].parent =
                (e.keys.filter (!·.optional))[rank e.keys ki].parent := by
              rw [hmjk]; exact bent_inj hc.mnames hpbj hbk
            have hnd := nodup'_filter_map (fun k : Key => k.parent) (fun k : Key => !k.optional)
              (hc.core.parents e hemem)
            exact nodup'_inj hnd (by simpa using hj'm) (by simpa using hj) (by simpa using hpar)
          · intro heq
            subst heq
            obtain ⟨pbj', ovj', hpbj', hovj', hlj2⟩ := hlj' _ hj
            rw [hlj] at hlj2
            rw [hmjk, hbk] at hpbj; cases hpbj
            rw [hov'] at hovj; cases hovj
            rfl
      rw [getV_setOwners_one _ hfilt _ hv hinner]
      simp only [ownerVal, hx, Option.map_some, hdom, hopt]
      rw [fill_getD_mand e.keys ps ki key hkeyk hopt hps]
      have hjp : rank e.keys ki < ps.length := hps ▸ hj
      simp [List.getElem?_eq_getElem hjp, encOwner, hopt, List.getD_eq_getElem?_getD]
    · -- Optional: unlinked, either by an assignment or as the absent row was.
      rw [fill_getD_opt e.keys ps ki key hkeyk hopt]
      by_cases hany : ∃ o ∈ b.effects.filter (isOwnerAssign T), assignsTo v o = true
      · obtain ⟨o, ho, hav⟩ := hany
        have hp : isParamAssign o = false := by
          cases hp : isParamAssign o
          · rfl
          · obtain ⟨j, hj, hjk, -⟩ := hpv o ho hp hav
            have := (hmand_mem j hj).2
            rw [hjk, hopt] at this; cases this
        obtain ⟨-, rfl⟩ := huv o ho hp hav
        have hfilt : (b.effects.filter (isOwnerAssign T)).filter (assignsTo v) =
            [.assign v 0 (.lit 0)] := by
          have hall : ∀ o' ∈ (b.effects.filter (isOwnerAssign T)).filter (assignsTo v),
              o' = .assign v 0 (.lit 0) := by
            intro o' ho'
            obtain ⟨ho'm, hav'⟩ := List.mem_filter.mp ho'
            cases hp' : isParamAssign o'
            · exact (huv o' ho'm hp' hav').2
            · obtain ⟨j, hj, hjk, -⟩ := hpv o' ho'm hp' hav'
              have := (hmand_mem j hj).2
              rw [hjk, hopt] at this; cases this
          obtain ⟨_, -, -, hcount⟩ := hun (.assign v 0 (.lit 0)) (List.mem_filter.mpr ⟨ho, by simp [hp]⟩)
          rw [List.count_filter (by simp [isParamAssign])] at hcount
          have hlen1 : ((b.effects.filter (isOwnerAssign T)).filter (assignsTo v)).length = 1 := by
            rw [← hcount, List.count_eq_length_filter]
            congr 1
            apply List.filter_congr
            intro o' ho'
            cases hav' : assignsTo v o'
            · symm
              rw [beq_eq_false_iff_ne]
              intro heq; subst heq; simp [assignsTo] at hav'
            · have := hall o' (List.mem_filter.mpr ⟨ho', hav'⟩)
              simp [this]
          match hL : (b.effects.filter (isOwnerAssign T)).filter (assignsTo v), hlen1 with
          | [y], _ => rw [hall y (by rw [hL]; simp)]
        rw [getV_setOwners_one _ hfilt _ hv hinner]
        simp [ownerVal, encOwner]
      · have hnone : (b.effects.filter (isOwnerAssign T)).filter (assignsTo v) = [] := by
          apply List.filter_eq_nil_iff.mpr
          intro o ho hav
          exact hany ⟨o, ho, hav⟩
        rw [getV_setOwners_none _ hnone, hbase]
        simp only [ownerAt, hm, he, hki, hkeyk, Option.bind_some, Option.map_some,
          Option.getD_some, habs hkex]
        have hb : e.baseOwners.getD ki key.base = none := by
          simp [Ent.baseOwners, List.getD_eq_getElem?_getD, List.getElem?_map, hkeyk,
            Key.base, hopt]
        rw [hb]

/-- On an update or a delete, each owner var keeps the row's owner. -/
theorem owner_slot_other {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} {e : Ent} {bi : Nat} {en : Built.Ent}
    (he : M.ents[a.ent]? = some e) (hbi : bent M T a.ent = some bi) (hen : T.ent? bi = some en)
    {k : Nat} (hk : k ∈ a.slots s) {r : Row} (hr : r.owners = (s.row a.ent k).owners)
    (X : Built.State) (hX : X.length = T.vars.length) (bd : List Nat)
    {v pb : Nat} {x : Var} (hx : T.var? v = some x) (hxk : x.kind = .owner bi pb) :
    getV (setOwners T bd k [] (zmap (ownerCols M T s) X)) v k =
      (ownerAt M T (s.put a.ent k r) bi pb k).getD x.base := by
  have hm := ment_of_bent hc.mnames hbi
  obtain ⟨hlt, hlen, -⟩ := hI bi en a.ent e hen hm he
  obtain ⟨hkl, -⟩ := Act.ex_of_mem_slots hk
  have hvX : v < X.length := by rw [hX]; exact (List.getElem?_eq_some_iff.mp hx).1
  show getV (zmap (ownerCols M T s) X) v k = _
  rw [getV_zmap_owner hx hxk hen (hlen ▸ hkl) hvX, ownerAt_put_owners hlt hkl hr]

/-! ## One binding of a Core₁ action -/

theorem rowVar_of_ofEnt {bi v : Nat} (h : OfEnt T bi v) : RowVar T v := by
  obtain ⟨x, hx, hk⟩ := h
  rcases hk with hk | ⟨n, b, hk⟩
  · exact ⟨x, hx, Or.inl ⟨bi, hk⟩⟩
  · exact ⟨x, hx, Or.inr ⟨bi, n, b, hk⟩⟩

/-- An owner var sets no row var. -/
theorem notRowVar_owner (hE : entsOk T = true) {v c p : Nat} {x : Var} (hx : T.var? v = some x)
    (hk : x.kind = .owner c p) : NotRowVar T v := by
  refine ⟨fun e' en hen hev => ?_, fun y hy => ?_⟩
  · obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hE hen
    rw [hev, hx] at hxe; cases hxe
    rw [hk] at hxk; cases hxk
  · rw [hx] at hy; cases hy
    exact ⟨fun e n b h => (by rw [hk] at h; cases h), fun e h => (by rw [hk] at h; cases h)⟩

theorem ownerEff_of (hE : entsOk T = true) {o : Eff} (h : isOwnerAssign T o = true) :
    OwnerEff T o := by
  unfold isOwnerAssign at h
  split at h
  · rename_i v rhs
    simp only [Option.any_eq_true] at h
    obtain ⟨x, hx, hk⟩ := h
    split at hk
    · rename_i c p hkd
      exact ⟨v, _, rfl, notRowVar_owner hE hx hkd⟩
    · cases hk
  · rename_i v
    simp only [Option.any_eq_true] at h
    obtain ⟨x, hx, hk⟩ := h
    split at hk
    · rename_i c p hkd
      exact ⟨v, _, rfl, notRowVar_owner hE hx hkd⟩
    · cases hk
  · cases h

/-- The guards of a Core₁ action on `enc1 s` and a successor `G t₀` are those of its row part on
`enc s` and `t₀`, and the D9 guards. -/
theorem guards_split {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} {e : Ent} {bi : Nat} {b : Built.Action}
    (hbi : bent M T a.ent = some bi) (hkey : keyOk M T a e bi b = true)
    (hloc : ∀ g ∈ (strip T b).guards, Built.Pred.local T bi g) (k : Nat) (ps : List Nat)
    {t t₀ : Built.State} (ht : ∀ v, OfEnt T bi v → getV t v k = getV t₀ v k) :
    (b.guards.all fun g => T.eval (enc1 M T s) t (k :: ps) [] g) =
      ((strip T b).guards.all (fun g => T.eval (enc M T s) t₀ [k] [] g) &&
        decide (a.kind = .delete → M.deleteOk s a.ent k = true)) := by
  have hd := d9_iff hc hI hbi hkey t (k :: ps)
  simp only [List.getD_cons_zero] at hd
  rw [Bool.eq_iff_iff]
  simp only [List.all_eq_true, Bool.and_eq_true, decide_eq_true_eq]
  have hrow : ∀ g ∈ (strip T b).guards,
      T.eval (enc1 M T s) t (k :: ps) [] g = T.eval (enc M T s) t₀ [k] [] g := by
    intro g hg
    rw [eval_params g (hloc g hg) []]
    simp only [List.getD_cons_zero]
    exact eval_local (fun v hv => getV_enc1_row (rowVar_of_ofEnt hv) k) ht g (hloc g hg) []
  constructor
  · intro h
    refine ⟨fun g hg => ?_, hd.mp fun g hgm _ => h g hgm⟩
    rw [← hrow g hg]
    exact h g (List.mem_filter.mp hg).1
  · intro ⟨h1, h2⟩ g hg
    cases hd9 : (isD9 g).isSome
    · have hgs : g ∈ (strip T b).guards := List.mem_filter.mpr ⟨hg, by simpa using hd9⟩
      rw [hrow g hgs]
      exact h1 g hgs
    · exact hd.mpr h2 g hg hd9

/-- Every owner assignment of a Core₁ action names an owner var of the action's own entity. -/
theorem keyOk_targets {M : Model} {a : Act} {e : Ent} {bi : Nat} {b : Built.Action}
    (hkey : keyOk M T a e bi b = true) :
    ∀ o ∈ b.effects.filter (isOwnerAssign T), ∃ w p rhs, o = .assign w p rhs ∧
      ∃ x pb, T.var? w = some x ∧ x.kind = .owner bi pb := by
  intro o ho
  by_cases hk : a.kind = .create
  · obtain ⟨-, ⟨l, hl, -, hass⟩, hun⟩ := keyOk_create hkey hk
    obtain ⟨hll, hlj⟩ := mapM_some hl
    cases hp : isParamAssign o
    · obtain ⟨v', rfl, hv', -⟩ := hun o (List.mem_filter.mpr ⟨ho, by simp [hp]⟩)
      simp only [List.mem_filterMap, List.mem_filter, Option.bind_eq_some_iff] at hv'
      obtain ⟨_, -, opb, -, hov⟩ := hv'
      obtain ⟨x, hx, hxk⟩ := ownerVar_spec hov
      exact ⟨v', 0, _, rfl, x, opb, hx, hxk⟩
    · have : o ∈ (b.effects.filter (isOwnerAssign T)).filter isParamAssign :=
        List.mem_filter.mpr ⟨ho, hp⟩
      rw [hass] at this
      obtain ⟨⟨pb', ov', jj⟩, hm', rfl⟩ := List.mem_map.mp this
      obtain ⟨j', hj', hj'e⟩ := List.getElem_of_mem hm'
      have := hlj j' (by simpa [hll] using hj')
      simp only [List.getElem_zipIdx, Option.bind_eq_some_iff, Option.map_eq_some_iff] at this
      obtain ⟨pbj, -, ovj, hovj, heq⟩ := this
      rw [hj'e] at heq
      simp only [Prod.mk.injEq] at heq
      obtain ⟨-, rfl, -⟩ := heq
      obtain ⟨x, hx, hxk⟩ := ownerVar_spec hovj
      exact ⟨ovj, 0, _, rfl, x, pbj, hx, hxk⟩
  · rw [(keyOk_other hkey hk).2] at ho
    simp at ho

/-- One binding of a Core₁ action: at slot `k` and parent slots `ps`, the built successors from
`enc1 s` are the encodings of the model's successors with the owners those slots give. -/
theorem bind_step1 {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} (ha : a ∈ M.acts) {b : Built.Action}
    (hab : actOk1 M T β.intMax a b = true) {e : Ent} {bi : Nat} {en : Built.Ent}
    (he : M.ents[a.ent]? = some e) (hbi : bent M T a.ent = some bi) (hen : T.ent? bi = some en)
    {k : Nat} (hk : k ∈ a.slots s) (ps : List Nat)
    (hps : a.kind = .create → ps.length = (e.keys.filter (!·.optional)).length)
    (hps' : a.kind ≠ .create → ps = []) (t : Built.State) :
    t ∈ (T.effects b (k :: ps) (enc1 M T s)).filter
        (fun t => b.guards.all fun g => T.eval (enc1 M T s) t (k :: ps) [] g) ↔
      (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none)
            (if a.kind = .create then fillOwners e.keys ps else e.baseOwners) (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  simp only [actOk1, he, hbi, Bool.and_eq_true] at hab
  obtain ⟨hkey, hrow⟩ := hab
  have hm := ment_of_bent hc.mnames hbi
  obtain ⟨hlt, hlen, hrowsI⟩ := hI bi en a.ent e hen hm he
  obtain ⟨hkl, hkex⟩ := Act.ex_of_mem_slots hk
  obtain ⟨hxr, -, -, hs, hxp, hxa, -⟩ := hrowsI _ (row_mem hkl)
  -- The row the check reads.
  have hxv : (s.row a.ent k).vals ∈
      (if a.kind = .create then [e.baseVals] else rowVals T β.intMax bi e) := by
    split
    · rename_i hcr; rw [if_pos hcr] at hkex; simp [hxa (by rw [hkex]; decide)]
    · rename_i hcr; rw [if_neg hcr] at hkex; exact hxp hkex
  obtain ⟨hloc, ex, xs, hy, hposts, hsame⟩ := actOk_row hrow he hbi hen
    (x := { ex := (s.row a.ent k).ex, vals := (s.row a.ent k).vals }) rfl rfl hxv hkex
  have hb := rowLocal_of_local hloc
  have hy' : encRow T bi e (s.row a.ent k) = some (ex, xs) := by
    rw [← hy]; exact encRow_ev rfl rfl
  have hEO := hc.ents
  -- The parts of the built action.
  have hp : b.params ≠ [] := by
    intro h0
    have := hb.params
    simp [strip, h0] at this
  have hl : ∀ x ∈ b.effects, isOwnerAssign T x = false → Built.Eff.local T bi x := by
    intro x hx hox
    exact hb.effects x (List.mem_filter.mpr ⟨hx, by simp [hox]⟩)
  have ho : ∀ x ∈ b.effects, isOwnerAssign T x = true → OwnerEff T x :=
    fun x _ hox => ownerEff_of hEO hox
  have hOwn : ∀ o ∈ b.effects.filter (isOwnerAssign T), ∃ w p rhs, o = .assign w p rhs ∧
      ∃ y c q, T.var? w = some y ∧ y.kind = .owner c q := by
    intro o ho'
    have hox := (List.mem_filter.mp ho').2
    unfold isOwnerAssign at hox
    split at hox
    all_goals first
      | (simp only [Option.any_eq_true] at hox
         obtain ⟨y, hy, hyk⟩ := hox
         split at hyk
         · rename_i c q hk'
           exact ⟨_, _, _, rfl, y, c, q, hy, hk'⟩
         · cases hyk)
      | cases hox
  have hoff : OwnersApart T (b.effects.filter (isOwnerAssign T)) := by
    intro e' en' hen'
    obtain ⟨⟨xe, hxe, hxk⟩, hcols⟩ := entsOk_spec hEO hen'
    refine ⟨fun o ho' w p rhs hoe hw => ?_, fun c hcm o ho' w p rhs hoe hw => ?_⟩
    · obtain ⟨w', p', rhs', hoe', y, c, q, hy, hyk⟩ := hOwn o ho'
      rw [hoe] at hoe'; cases hoe'
      rw [hw, hxe] at hy; cases hy
      rw [hxk] at hyk; cases hyk
    · obtain ⟨w', p', rhs', hoe', y, c', q, hy, hyk⟩ := hOwn o ho'
      rw [hoe] at hoe'; cases hoe'
      obtain ⟨z, hz, hzk⟩ := hcols c hcm
      rw [hw, hz] at hy; cases hy
      rcases hzk with hzk | ⟨n, b', hzk⟩ <;> rw [hzk] at hyk <;> cases hyk
  have hcol : ∀ v, ColVar T bi v → OffOwners T (b.effects.filter (isOwnerAssign T)) v := by
    intro v ⟨y, hy, n, b', hyk⟩ o ho' w p rhs hoe hw
    obtain ⟨w', p', rhs', hoe', y', c, q, hy', hyk'⟩ := hOwn o ho'
    rw [hoe] at hoe'; cases hoe'
    rw [hw, hy] at hy'; cases hy'
    rw [hyk] at hyk'; cases hyk'
  have hent : ∀ e' en', T.ent? e' = some en' → RowVar T en'.exists ∧ ∀ c ∈ en'.columns, RowVar T c := by
    intro e' en' hen'
    obtain ⟨⟨xe, hxe, hxk⟩, hcols⟩ := entsOk_spec hEO hen'
    exact ⟨⟨xe, hxe, Or.inl ⟨e', hxk⟩⟩, fun c hcm => rowVar_of_ofEnt (hcols c hcm)⟩
  -- The successors: the row part's from `enc s`, owner columns laid over, owners assigned.
  have hsucc : T.effects b (k :: ps) (enc1 M T s) =
      (T.effects (strip T b) [k] (enc M T s)).map
        (fun t₀ => setOwners T (k :: ps) k (b.effects.filter (isOwnerAssign T))
          (zmap (ownerCols M T s) t₀)) := by
    rw [effects_owners hp rfl hl ho hoff hcol, enc1,
      effects_comm (rowComm_ovl M s) hent hb.effects, List.map_map]
    rfl
  have hG : ∀ t₀ : Built.State, ∀ v, OfEnt T bi v →
      getV (setOwners T (k :: ps) k (b.effects.filter (isOwnerAssign T)) (zmap (ownerCols M T s) t₀)) v k =
        getV t₀ v k := by
    intro t₀ v hv
    rw [getV_setOwners_ofEnt (fun o ho' => ho o (List.mem_filter.mp ho').1 (List.mem_filter.mp ho').2) hv,
      getV_zmap (fun col => ownerCols_row (rowVar_of_ofEnt hv) col)]
  have hslot := fun t₀ => slot_step (entVars_of_entsOk hEO bi) hc.tnames hen
    (mem_vars_of_ok1 hc.vars hc.names hEO hc.mnames hen hm he) hm he hb (hlen ▸ hkl) hlt hkl hy'
    (fun r hr => Option.isSome_iff_exists.mp (hposts r hr).2.2.1) hsame t₀
  have hpo := post_owners (m := β.intMax) (e := e) (hc.core.copies a ha)
    (if a.kind = .create then fillOwners e.keys ps else e.baseOwners) (s.row a.ent k)
  -- The post-state of a model successor, encoded.
  have hfin : ∀ r₀ ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) []
        { ex := (s.row a.ent k).ex, vals := (s.row a.ent k).vals },
      setOwners T (k :: ps) k (b.effects.filter (isOwnerAssign T))
          (zmap (ownerCols M T s) (enc M T (s.put a.ent k r₀))) =
        enc1 M T (s.put a.ent k { r₀ with
          owners := if a.kind = .create then (if a.kind = .create then fillOwners e.keys ps else e.baseOwners)
            else (s.row a.ent k).owners,
          runs := if a.kind = .create then [] else (s.row a.ent k).runs }) := by
    intro r₀ _
    rw [enc_ev (put_ev s a.ent k (r := r₀) (r' := { r₀ with
          owners := if a.kind = .create then (if a.kind = .create then fillOwners e.keys ps else e.baseOwners)
            else (s.row a.ent k).owners,
          runs := if a.kind = .create then [] else (s.row a.ent k).runs }) rfl rfl)]
    apply fin_owner hc.tnames hm rfl (fun en' hen' => by rw [hen] at hen'; cases hen'; exact hlen ▸ hkl)
      (keyOk_targets hkey) _ enc_length
    intro v x pb hx hxk
    by_cases hcr : a.kind = .create
    · exact owner_slot_create hc hI hcr he hbi hen hkey hk (hps hcr) (by simp [hcr]) _ enc_length hx hxk
    · rw [(keyOk_other hkey hcr).2]
      exact owner_slot_other hc hI he hbi hen hk (by simp [hcr]) _ enc_length _ hx hxk
  rw [hsucc]
  simp only [List.mem_filter, List.mem_map]
  constructor
  · rintro ⟨⟨t₀, ht₀, rfl⟩, hP⟩
    rw [guards_split hc hI hbi hkey hb.guards k ps (hG t₀)] at hP
    simp only [Bool.and_eq_true, decide_eq_true_eq] at hP
    obtain ⟨r₀, hr₀, rfl⟩ := (hslot t₀).mp (List.mem_filter.mpr ⟨ht₀, hP.1⟩)
    refine ⟨hP.2, _, ?_, hfin r₀ hr₀⟩
    rw [hpo]
    exact List.mem_map.mpr ⟨r₀, hr₀, rfl⟩
  · rintro ⟨hd, r, hr, rfl⟩
    rw [hpo] at hr
    obtain ⟨r₀, hr₀, rfl⟩ := List.mem_map.mp hr
    have ht₀ := (hslot (enc M T (s.put a.ent k r₀))).mpr ⟨r₀, hr₀, rfl⟩
    obtain ⟨ht₀m, ht₀g⟩ := List.mem_filter.mp ht₀
    refine ⟨⟨_, ht₀m, hfin r₀ hr₀⟩, ?_⟩
    rw [← hfin r₀ hr₀, guards_split hc hI hbi hkey hb.guards k ps (hG _)]
    simp only [ht₀g, Bool.true_and, decide_eq_true_eq]; exact hd

/-! ## One action, every binding -/

theorem candidates_enc1 {M : Model} (hE : entsOk T = true) (s : State) (p : Param) :
    T.candidates (enc1 M T s) p = T.candidates (enc M T s) p := by
  simp only [TS.candidates]
  split
  · rfl
  · rename_i en hen
    obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hE hen
    have hrv : RowVar T en.exists := ⟨xe, hxe, Or.inl ⟨_, hxk⟩⟩
    simp only [getV_enc1_row hrv]

/-- The slots a parent param binds are the parent's present slots. -/
theorem candidates_parent {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {ip pb : Nat} (hpb : bent M T ip = some pb) (hip : ip < M.ents.length) :
    T.candidates (enc1 M T s) ⟨pb, .parent⟩ = s.presentSlots ip := by
  obtain ⟨enp, henp⟩ := ent_of_bent hpb
  have hm := ment_of_bent hc.mnames hpb
  have he : M.ents[ip]? = some M.ents[ip] := List.getElem?_eq_getElem hip
  obtain ⟨-, hlen, hrows⟩ := hI pb enp ip _ henp hm he
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents henp
  rw [candidates_enc1 hc.ents]
  simp only [TS.candidates, henp, State.presentSlots, hlen]
  apply List.filter_congr
  intro j hj
  have hj := List.mem_range.mp hj
  rw [getV_enc_exists henp hm he hxe hxk hj (hrows _ (row_mem (hlen ▸ hj))).2.2.2.1, encEx_one]

/-- The slots param 0 of a Core₁ action binds are the model action's. -/
theorem candidates_row {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} {e : Ent} {bi : Nat} {en : Built.Ent}
    (he : M.ents[a.ent]? = some e) (hbi : bent M T a.ent = some bi) (hen : T.ent? bi = some en) :
    T.candidates (enc1 M T s) ⟨bi, if a.kind = .create then .new else .existing⟩ = a.slots s := by
  have hm := ment_of_bent hc.mnames hbi
  obtain ⟨-, hlen, hrows⟩ := hI bi en a.ent e hen hm he
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  have h := bindings_enc (M := M) (s := s) (b := { name := "", params :=
      [⟨bi, if a.kind = .create then .new else .existing⟩], guards := [], effects := [] })
    hen hm he rfl rfl hxe hxk hlen (fun k hk => (hrows _ (row_mem (hlen ▸ hk))).2.2.2.1)
  simp only [TS.bindings, List.foldr_cons, List.foldr_nil] at h
  rw [candidates_enc1 hc.ents]
  have hinj : ∀ (l1 l2 : List Nat), (l1.flatMap fun k => [[k]]) = l2.map ([·]) → l1 = l2 := by
    intro l1
    induction l1 with
    | nil => intro l2 h; cases l2 <;> simp_all
    | cons x xs ih =>
      intro l2 h
      cases l2 with
      | nil => simp at h
      | cons y ys =>
        simp only [List.flatMap_cons, List.singleton_append, List.map_cons, List.cons.injEq,
          List.singleton_inj] at h
        rw [h.1.1, ih ys h.2]
  exact hinj _ _ (by simpa using h)

theorem cartesian_length {α : Type} : ∀ {ls : List (List α)} {l : List α},
    l ∈ cartesian ls → l.length = ls.length
  | [], l, h => by simp [cartesian] at h; subst h; rfl
  | xs :: rest, l, h => by
    simp only [cartesian, List.mem_flatMap, List.mem_map] at h
    obtain ⟨_, _, l', hl', rfl⟩ := h
    simp [cartesian_length hl']

/-- One Core₁ action: its built successors from `enc1 s`, over all bindings, are the encodings
of the model's successors of that action. -/
theorem act_step1 {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} (ha : a ∈ M.acts) {b : Built.Action}
    (hab : actOk1 M T β.intMax a b = true) (t : Built.State) :
    t ∈ (T.bindings (enc1 M T s) b.params).flatMap (fun bd =>
        (T.effects b bd (enc1 M T s)).filter fun t =>
          b.guards.all fun g => T.eval (enc1 M T s) t bd [] g) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) os (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have hab' := hab
  unfold actOk1 at hab'
  cases he : M.ents[a.ent]? with
  | none => simp [he] at hab'
  | some e =>
  cases hbi : bent M T a.ent with
  | none => simp [he, hbi] at hab'
  | some bi =>
  obtain ⟨en, hen⟩ := ent_of_bent hbi
  simp only [he, hbi, Bool.and_eq_true] at hab'
  obtain ⟨hkey, hrow⟩ := hab'
  -- The params: the row's, then one parent per mandatory key on a create.
  have hloc : Built.Action.local T bi a.kind (strip T b) = true := by
    have hm := ment_of_bent hc.mnames hbi
    unfold actOk at hrow
    simp only [he, hbi, hen, Bool.and_eq_true] at hrow
    exact hrow.1
  have hb := rowLocal_of_local hloc
  obtain ⟨p0, P, hbp, hp0⟩ : ∃ p0 P, b.params = p0 :: P ∧
      p0 = ⟨bi, if a.kind = .create then .new else .existing⟩ := by
    have := hb.params
    cases hbp : b.params with
    | nil => simp [strip, hbp] at this
    | cons p0 P =>
      simp only [strip, hbp, List.take_succ_cons, List.take_zero, List.cons.injEq,
        and_true] at this
      exact ⟨p0, P, rfl, this⟩
  subst hp0
  rw [hbp]
  simp only [TS.bindings, List.foldr_cons]
  rw [show List.foldr (fun p acc => (T.candidates (enc1 M T s) p).flatMap fun k => acc.map (k :: ·)) [[]] P
      = T.bindings (enc1 M T s) P from rfl, candidates_row hc hI he hbi hen,
    bindings_cartesian]
  simp only [List.mem_flatMap, List.mem_map]
  have hstep := fun k hk ps hps hps' => bind_step1 hc hI ha hab he hbi hen (k := k) hk ps hps hps' t
  by_cases hcr : a.kind = .create
  · obtain ⟨hplen, ⟨l, hl, hpar, -⟩, -⟩ := keyOk_create hkey hcr
    obtain ⟨hll, hlj⟩ := mapM_some hl
    -- The parent params bind the parents' present slots, in key order.
    have hPc : P.map (T.candidates (enc1 M T s)) =
        (e.keys.filter (!·.optional)).map fun key => s.presentSlots key.parent := by
      have hPl : P.length = (e.keys.filter (!·.optional)).length := by
        simpa [hbp] using hplen
      apply List.ext_getElem (by simp [hPl])
      intro j h1 h2
      simp only [List.getElem_map]
      have hjm : j < (e.keys.filter (!·.optional)).length := by simpa using h2
      have := hlj j (by simpa using hjm)
      simp only [List.getElem_zipIdx, Option.bind_eq_some_iff, Option.map_eq_some_iff] at this
      obtain ⟨pbj, hpbj, ovj, -, heq⟩ := this
      have hpj := hpar (l[j]'(by simpa [hll] using hjm)) (List.getElem_mem _)
      rw [← heq] at hpj
      simp only [hbp, List.getElem?_cons_succ, Nat.zero_add] at hpj
      have hPj : P[j]'(by simpa using h1) = ⟨pbj, .parent⟩ :=
        Option.some.inj ((List.getElem?_eq_getElem _).symm.trans hpj)
      rw [hPj]
      have hkm := List.getElem_mem hjm
      simp only [List.mem_filter] at hkm
      have hip : (e.keys.filter (!·.optional))[j].parent < M.ents.length :=
        hc.core.parentLt e (List.mem_of_getElem? he) _ hkm.1
      exact candidates_parent hc hI hpbj hip
    simp only [Option.some.injEq, exists_eq_left']
    rw [hPc, ownerChoices_create hc.core ha hcr]
    simp only [List.mem_map]
    constructor
    · rintro ⟨_, ⟨k, hk, ps, hps, rfl⟩, ht⟩
      obtain ⟨hd, r, hr, rfl⟩ := (hstep k hk ps (fun _ => (cartesian_length hps).trans (by simp))
        (fun h => absurd hcr h)).mp ht
      simp only [hcr, ↓reduceIte] at hr
      exact ⟨k, hk, hd, _, ⟨ps, hps, rfl⟩, r, hr, rfl⟩
    · rintro ⟨k, hk, hd, os, ⟨ps, hps, rfl⟩, r, hr, rfl⟩
      refine ⟨_, ⟨k, hk, ps, hps, rfl⟩, (hstep k hk ps (fun _ => (cartesian_length hps).trans (by simp))
        (fun h => absurd hcr h)).mpr ⟨hd, r, ?_, rfl⟩⟩
      simpa [hcr] using hr
  · obtain ⟨hP, -⟩ := keyOk_other hkey hcr
    have hP0 : P = [] := by
      cases P with
      | nil => rfl
      | cons q Q => simp [hbp, List.zipIdx_cons] at hP
    subst hP0
    simp only [List.map_nil, cartesian, List.mem_singleton, exists_eq_left,
      Option.some.injEq, exists_eq_left']
    have hoc : a.ownerChoices e s = [e.baseOwners] := by
      simp [Act.ownerChoices, hcr]
    rw [hoc]
    simp only [List.mem_singleton, exists_eq_left]
    constructor
    · rintro ⟨_, ⟨k, hk, rfl⟩, ht⟩
      obtain ⟨hd, r, hr, rfl⟩ := (hstep k hk [] (fun h => absurd h hcr) (fun _ => rfl)).mp ht
      simp only [hcr, ↓reduceIte] at hr
      exact ⟨k, hk, hd, r, hr, rfl⟩
    · rintro ⟨k, hk, hd, r, hr, rfl⟩
      exact ⟨_, ⟨k, hk, rfl⟩, (hstep k hk [] (fun h => absurd h hcr) (fun _ => rfl)).mpr
        ⟨hd, r, by simpa [hcr] using hr, rfl⟩⟩

/-! ## The successors and the invariant -/

/-- The step of the theorem for `Core₁`: from `enc1 s` with `s` satisfying `Inv1`, the built
successors by an action of a name are the encodings of the model's by the action of that name. -/
theorem succ_enc1 {M : Model} {β : Bounds} (hc : Checked1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) (t : Built.State) (n : String) :
    (∃ j b, T.acts[j]? = some b ∧ b.name = n ∧ (j, t) ∈ T.succ (enc1 M T s)) ↔
      ∃ l t0 a, (l, t0) ∈ M.succ β.intMax s ∧ M.acts[l.act]? = some a ∧ a.name = n ∧
        t = enc1 M T t0 := by
  constructor
  · rintro ⟨j, b, hb, rfl, hj⟩
    obtain ⟨b', hb', ht⟩ := (mem_succ_iff _ j t).mp hj
    rw [hb] at hb'; cases hb'
    have hbm := List.mem_of_getElem? hb
    obtain ⟨a, ha, han⟩ := hc.named b hbm
    obtain ⟨b', hf, hab⟩ := hc.acts a ha
    rw [han, find?_name (name := (·.name)) hc.anames hbm] at hf
    cases hf
    obtain ⟨e, he, k, hk, hd, os, hos, r, hr, rfl⟩ := (act_step1 hc hI ha hab t).mp ht
    obtain ⟨ja, hja⟩ := List.mem_iff_getElem?.mp ha
    obtain ⟨l, hl, hla⟩ := (succ_core1_label hc.core ja).mpr
      ⟨a, hja, e, he, k, hk, hd, os, hos, r, hr, rfl⟩
    exact ⟨l, _, a, hl, hla ▸ hja, han, rfl⟩
  · rintro ⟨l, t0, a, hl, hla, rfl, rfl⟩
    obtain ⟨a', hja, e, he, k, hk, hd, os, hos, r, hr, rfl⟩ :=
      (succ_core1_label hc.core l.act).mp ⟨l, hl, rfl⟩
    rw [hla] at hja; cases hja
    have ha := List.mem_of_getElem? hla
    obtain ⟨b, hf, hab⟩ := hc.acts a ha
    have hbn : b.name = a.name := by simpa using List.find?_some hf
    obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp (List.mem_of_find?_eq_some hf)
    exact ⟨j, b, hj, hbn, (mem_succ_iff _ j _).mpr
      ⟨b, hj, (act_step1 hc hI ha hab _).mpr ⟨e, he, k, hk, hd, os, hos, r, hr, rfl⟩⟩⟩

/-- The row `post_owners` puts back: the owners a create binds, the row's own otherwise. -/
def fixRow (a : Act) (os : List (Option Nat)) (x r : Row) : Row :=
  { r with owners := if a.kind = .create then os else x.owners,
           runs := if a.kind = .create then [] else x.runs }

/-- Lemma I1 of `Core₁`, the step: `Inv1` holds of every successor of a state satisfying it. -/
theorem inv_succ1 {M : Model} {β : Bounds} (hc : Base1 M T β) {s : State}
    (hI : Inv1 M T β.intMax s) {l : Label} {t : State} (hl : (l, t) ∈ M.succ β.intMax s) :
    Inv1 M T β.intMax t := by
  obtain ⟨a, hja, e, he, k, hk, -, os, hos, r, hr, rfl⟩ :=
    (succ_core1_label hc.core l.act).mp ⟨l, hl, rfl⟩
  have ha := List.mem_of_getElem? hja
  obtain ⟨b, hab⟩ := hc.ok a ha
  have hab' := hab
  unfold actOk1 at hab'
  cases hbi : bent M T a.ent with
  | none => simp [he, hbi] at hab'
  | some bi =>
  obtain ⟨en, hen⟩ := ent_of_bent hbi
  simp only [he, hbi, Bool.and_eq_true] at hab'
  have hm := ment_of_bent hc.mnames hbi
  obtain ⟨hlt, hlen, hrowsI⟩ := hI bi en a.ent e hen hm he
  obtain ⟨hkl, hkex⟩ := Act.ex_of_mem_slots hk
  obtain ⟨hxr, hol, hmand, -, hxp, hxa, -⟩ := hrowsI _ (row_mem hkl)
  have hxv : (s.row a.ent k).vals ∈
      (if a.kind = .create then [e.baseVals] else rowVals T β.intMax bi e) := by
    split
    · rename_i hcr; rw [if_pos hcr] at hkex; simp [hxa (by rw [hkex]; decide)]
    · rename_i hcr; rw [if_neg hcr] at hkex; exact hxp hkex
  obtain ⟨-, -, -, -, hposts, -⟩ := actOk_row hab'.2 he hbi hen
    (x := { ex := (s.row a.ent k).ex, vals := (s.row a.ent k).vals }) rfl rfl hxv hkex
  rw [post_owners (hc.core.copies a ha)] at hr
  obtain ⟨r₀, hr₀, rfl⟩ := List.mem_map.mp hr
  have h9 := hposts r₀ hr₀
  have hshape := Act.post_shape hr₀
  -- The new row satisfies the invariant.
  have hnew : r₀.runs = [] →
      (fixRow a os (s.row a.ent k) r₀).runs = [] ∧
      (fixRow a os (s.row a.ent k) r₀).owners.length = e.keys.length ∧
      (∀ ki key, e.keys[ki]? = some key → key.optional = false →
        ((fixRow a os (s.row a.ent k) r₀).owners.getD ki key.base).isSome) := by
    intro _
    by_cases hcr : a.kind = .create
    · rw [ownerChoices_create hc.core ha hcr] at hos
      obtain ⟨ps, hps, rfl⟩ := List.mem_map.mp hos
      have hpl := cartesian_length hps
      simp only [List.length_map] at hpl
      simp only [fixRow, hcr, ↓reduceIte]
      refine ⟨trivial, fillOwners_length _ _, fun ki key hkey hmk => ?_⟩
      have hkl' : ki < (fillOwners e.keys ps).length := by
        rw [fillOwners_length]; exact (List.getElem?_eq_some_iff.mp hkey).1
      have h1 : (fillOwners e.keys ps).getD ki key.base = (fillOwners e.keys ps).getD ki none := by
        simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hkl']
      rw [h1, fill_getD_mand e.keys ps ki key hkey hmk hpl]
      have hj := (List.getElem?_eq_some_iff.mp (mand_rank e.keys ki key hkey hmk)).1
      simp [List.getElem?_eq_getElem (hpl ▸ hj)]
    · simp only [fixRow, hcr, ↓reduceIte]
      exact ⟨hxr, hol, hmand⟩
  intro bi' en' i' e' hen' hm' he'
  obtain ⟨hlt', hlen', hrows'⟩ := hI bi' en' i' e' hen' hm' he'
  refine ⟨by simpa [State.put] using hlt', by rw [State.length_rows_put]; exact hlen',
    fun r' hr' => ?_⟩
  obtain ⟨k', hk', rfl⟩ := mem_rows_iff.mp hr'
  rw [State.length_rows_put] at hk'
  by_cases hik : i' = a.ent ∧ k' = k
  · obtain ⟨rfl, rfl⟩ := hik
    have : bi' = bi := ment_inj hc.tnames hm' hm
    subst this
    rw [hen] at hen'; cases hen'
    rw [he] at he'; cases he'
    rw [State.row_put_same s _ _ _ hlt hkl]
    obtain ⟨-, hru, hsome, hpres, -⟩ := h9
    obtain ⟨h1, h2, h3⟩ := hnew hru
    refine ⟨h1, h2, h3, ?_, ?_, ?_, ?_⟩
    · rw [show ∀ (o : List (Option Nat)) (u : List Nat),
          encRow T bi' e { ex := r₀.ex, vals := r₀.vals, owners := o, runs := u } = encRow T bi' e r₀
          from fun o u => encRow_ev rfl rfl]
      exact hsome
    · exact hpres
    · intro hnp
      show r₀.vals = e.baseVals
      cases hkd : a.kind
      · exact absurd ((hshape.1 hkd).1) hnp
      · have := (hshape.2.1 hkd).1
        rw [this, hkex, hkd] at hnp
        exact absurd rfl hnp
      · have := hshape.2.2 hkd
        rw [this]
    · intro habs
      exfalso
      show False
      cases hkd : a.kind
      · have := (hshape.1 hkd).1
        simp only at habs
        rw [this] at habs; cases habs
      · have := (hshape.2.1 hkd).1
        simp only at habs
        rw [this, hkex, hkd] at habs; cases habs
      · have := hshape.2.2 hkd
        simp only at habs
        rw [this] at habs; cases habs
  · rw [State.row_put_other s a.ent k i' k' _ (by omega)]
    exact hrows' _ (row_mem hk')

/-! ## The reachable graphs of Core₁ -/

theorem inv_reach1 {M : Model} {β : Bounds} (hc : Base1 M T β)
    (hinv0 : ∀ s ∈ M.inits β, Inv1 M T β.intMax s) {s : State} (h : (M.lts β).Reach s) :
    Inv1 M T β.intMax s := by
  induction h with
  | init h => exact hinv0 _ h
  | step _ hst ih => exact inv_succ1 hc ih hst

/-- The theorem for `Core₁`, given its initial states: the built system's reachable states are
the encodings `enc1` of the model's, and from each, the built steps by an action of a name are
the encodings of the model's steps by the action of that name. -/
theorem reach_enc1 {M : Model} {β : Bounds} (hc : Checked1 M T β)
    (hinit : ∀ t, t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = enc1 M T s)
    (hinv0 : ∀ s ∈ M.inits β, Inv1 M T β.intMax s) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) := by
  have hstep : ∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0 := by
    intro s hs n t
    simp only [builtLts, namedLts]
    rw [succ_enc1 hc (inv_reach1 hc hinv0 hs) t n]
    constructor
    · rintro ⟨l, t0, a, hl, ha, hn, rfl⟩
      exact ⟨t0, ⟨l, a, hl, ha, hn⟩, rfl⟩
    · rintro ⟨t0, ⟨l, a, hl, ha, hn⟩, rfl⟩
      exact ⟨l, t0, a, hl, ha, hn, rfl⟩
  refine ⟨fun t => ⟨fun h => ?_, fun ⟨s, hs, ht⟩ => ?_⟩, hstep⟩
  · induction h with
    | init h =>
      obtain ⟨s, hs, rfl⟩ := (hinit _).mp h
      exact ⟨s, LTS.Reach.init hs, rfl⟩
    | step _ hst ih =>
      obtain ⟨s, hs, rfl⟩ := ih
      obtain ⟨t0, ⟨l, -, hl, -⟩, rfl⟩ := (hstep s hs _ _).mp hst
      exact ⟨t0, LTS.Reach.step hs (show (M.lts β).step s l t0 from hl), rfl⟩
  · subst ht
    induction hs with
    | init h => exact LTS.Reach.init ((hinit _).mpr ⟨_, h, rfl⟩)
    | @step s0 l t0 hs hst ih =>
      obtain ⟨a, ha, -⟩ := (succ_core1_label hc.core l.act).mp ⟨l, hst, rfl⟩
      exact LTS.Reach.step (ih ⟨s0, hs, rfl⟩) ((hstep s0 hs a.name _).mpr ⟨t0, ⟨l, a, hst, ha, rfl⟩, rfl⟩)

end RdraIsh.Deep
