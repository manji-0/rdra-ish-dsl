import RdraIsh.Deep.LocalSkModel
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The built steps of a split use case of any number of steps

docs/design/lean-deep-compile.md, "Split use cases". What `checkSk` gives (`SKCtx`), and step
`n`'s built action under one binding: where its run guards hold on the run columns, it steps as
its stripped action, and sets the run columns as its run assignments say (`stepN_bind`).
-/

namespace RdraIsh.Deep

/-! ## Lists that agree pointwise -/

theorem all2_mem {α β : Type} {f : α → β → Bool} :
    ∀ {xs : List α} {ys : List β}, all2 f xs ys = true → ∀ x ∈ xs, ∃ y ∈ ys, f x y = true
  | [], [], _, x, hx => by simp at hx
  | [], _ :: _, h, _, _ => by simp [all2] at h
  | _ :: _, [], h, _, _ => by simp [all2] at h
  | a :: as, b :: bs, h, x, hx => by
    simp only [all2, Bool.and_eq_true] at h
    rcases List.mem_cons.mp hx with rfl | hx
    · exact ⟨b, List.mem_cons_self .., h.1⟩
    · obtain ⟨y, hy, hf⟩ := all2_mem h.2 x hx
      exact ⟨y, List.mem_cons_of_mem _ hy, hf⟩

theorem all2_all {α β : Type} {f : α → β → Bool} {F : α → Bool} {G : β → Bool}
    (hFG : ∀ x y, f x y = true → F x = G y) :
    ∀ {xs : List α} {ys : List β}, all2 f xs ys = true → xs.all F = ys.all G
  | [], [], _ => rfl
  | [], _ :: _, h => by simp [all2] at h
  | _ :: _, [], h => by simp [all2] at h
  | a :: as, b :: bs, h => by
    simp only [all2, Bool.and_eq_true] at h
    simp only [List.all_cons, hFG a b h.1, all2_all hFG h.2]

/-! ## The run assignments -/

theorem runsAfterK_filter (r0 : Nat) (bd : List Nat) :
    ∀ (xs : List Eff) (Rs : List (List Nat)),
      runsAfterK r0 bd xs Rs = runsAfterK r0 bd (xs.filter (·.runFrom r0)) Rs
  | [], _ => rfl
  | x :: xs, Rs => by
    by_cases hx : x.runFrom r0 = true
    · simp only [List.filter_cons, hx, ↓reduceIte, runsAfterK, List.foldl_cons]
      exact runsAfterK_filter r0 bd xs _
    · have hx' : x.runFrom r0 = false := by simpa using hx
      simp only [List.filter_cons, hx', Bool.false_eq_true, ↓reduceIte, runsAfterK,
        List.foldl_cons, runStepK_ne hx']
      exact runsAfterK_filter r0 bd xs Rs

/-- The run columns after run assignments given as `(var, param, mark)`. -/
def specFold (r0 : Nat) (P : List Nat) (specs : List (Nat × Nat × Nat))
    (Rs : List (List Nat)) : List (List Nat) :=
  specs.foldl (fun Rs (v, p, y) => setCol Rs (v - r0) (P.getD p 0) y) Rs

theorem runsAfterK_spec {r0 : Nat} {bd : List Nat} :
    ∀ {xs : List Eff} {specs : List (Nat × Nat × Nat)} (Rs : List (List Nat)),
      all2 (fun e (v, p, x) => isRunAssign v p x e) xs specs = true →
      (∀ sp ∈ specs, r0 ≤ sp.1) →
      runsAfterK r0 bd xs Rs = specFold r0 bd specs Rs
  | [], [], _, _, _ => rfl
  | [], _ :: _, _, h, _ => by simp [all2] at h
  | _ :: _, [], _, h, _ => by simp [all2] at h
  | x :: xs, (v, p, y) :: specs, Rs, h, hv => by
    simp only [all2, Bool.and_eq_true] at h
    have hx : x = .assign v p (.lit y) := by
      obtain ⟨h1, -⟩ := h
      match x, h1 with
      | .assign v' q (.lit y'), h1 =>
        simp only [isRunAssign, Bool.and_eq_true, beq_iff_eq] at h1
        obtain ⟨⟨rfl, rfl⟩, rfl⟩ := h1
        rfl
    subst hx
    have hv0 : r0 ≤ v := hv (v, p, y) (List.mem_cons_self ..)
    simp only [runsAfterK, specFold, List.foldl_cons, runStepK, hv0, ↓reduceIte] at *
    exact runsAfterK_spec _ h.2 fun sp hsp => hv sp (List.mem_cons_of_mem _ hsp)

theorem runAssignsK_of {r0 : Nat} {xs : List Eff} {specs : List (Nat × Nat × Nat)}
    (h : all2 (fun e (v, p, x) => isRunAssign v p x e) (xs.filter (·.runFrom r0)) specs = true)
    (hv : ∀ sp ∈ specs, r0 ≤ sp.1) : RunAssignsK r0 xs := by
  intro x hx hxr
  obtain ⟨⟨v, p, y⟩, hsp, hf⟩ := all2_mem h x (List.mem_filter.mpr ⟨hx, hxr⟩)
  have hv0 : r0 ≤ v := hv _ hsp
  match x, hf with
  | .assign v' q (.lit y'), hf =>
    simp only [isRunAssign, Bool.and_eq_true, beq_iff_eq] at hf
    obtain ⟨⟨rfl, rfl⟩, rfl⟩ := hf
    exact ⟨v' - r0, q, y', by rw [Nat.add_sub_cancel' hv0]⟩

/-! ## The run guards -/

/-- The guard `run(param p) == x` of a run var of an enumeration reads its column at the
param's slot. -/
theorem eval_runGuardK {T : TS} {r0 : Nat} {S0 t : Built.State} (hl : S0.length = r0)
    (Rs : List (List Nat)) {P B : List Nat} {i p x : Nat} {xv : Var}
    (hx : T.var? (r0 + i) = some xv) (hd : ∃ vs, xv.dom = .enum vs)
    {g : Pred} (hg : isRunGuard (r0 + i) p x g = true) :
    T.eval (S0 ++ Rs) t P B g = ((Rs.getD i []).getD (P.getD p 0) 0 == x) := by
  obtain ⟨vs, hdom⟩ := hd
  match g, hg with
  | .cmp (.slot v (.param q)) .eq (.lit y), hg =>
    simp only [isRunGuard, Bool.and_eq_true, beq_iff_eq] at hg
    obtain ⟨⟨rfl, rfl⟩, rfl⟩ := hg
    simp only [TS.eval, TS.operand, TS.slotAt, getV_app_ge hl, hx, Option.map_some, hdom,
      compareOps, numericDom, Dom.numeric]
    simp [Built.ordered]
    rw [Bool.eq_iff_iff, beq_iff_eq, beq_iff_eq]
    exact Nat.compare_eq_eq

end RdraIsh.Deep
