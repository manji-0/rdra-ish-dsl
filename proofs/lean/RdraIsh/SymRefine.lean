import RdraIsh.SymActModel

/-!
# Refined groups: one group per action and binding (docs/design/symbolic-engine.md)

The symbolic engine learns an action's steps one binding at a time when it splits the
action's group (`learn::Refine`): one group per action `a` and slots `sl` of its
parameters, which reads the cells `stepCells a sl` (`TransitionSystem::step_cells`).
`SymbolicCert.lean` proves the
certificate for any family of groups, each local to its read set (`SymCert.Local`,
`step_iff_learned`). This file gives the two facts that make the refined family such a
family, on the slot model of `SymActions.lean`:

- **Cells.** A state reads as a valuation of cells (`Cell`, `cell`): a slot of an existence,
  of a column or of an owner, or the clock. `SymActModel.lean` works with whole variables;
  here every slot is a cell of its own.
- **`Pred.eval_agree`.** A predicate's value at the slots `sl` depends only on the cells
  `predCells sl` names, in the pre-state and in the successor: a term at a parameter, or at
  its slot in the successor, reads one cell; a term at a quantifier's slot reads every slot
  of its variable; a quantifier reads every slot of its entity's existence
  (`pred_cells_at`).
- **`Bound.local`.** One step of `a` at `sl`, for any choice, is enabled on two states that
  agree on `stepCells a sl` alike, and writes the same values to the same cells (`wmap`);
  every other cell keeps its value (`post_wmap`). This is `SymCert.Local` for the group
  `(a, sl)`: the moves the generator lists from a state, each a write map, depend only on
  those cells.
- **`Refine.reach_eq`.** The relation of the refined groups, any action either whole or one
  binding at a time (`refined`), is the cone system's, so their reachable sets are one.
  Saturation computes the least set closed under it (`SymCert.eq_reach_of_least`), whatever
  the grouping: the set and its count do not change.

The parameters' roles bind slots by their existence alone (`roleOk`, the code's
`candidate_slots`); the link of a `Parent`, the run mark of an `Earlier` and the event mark of
a `Triggered` parameter are guards (`GuardWhy::Owner`, `Run`, `Raised`), which
`Pred.eval_agree` covers.
-/

namespace RdraIsh.SymAct

open LTS
open Act (Role Param Binding Rows)

variable {K E C O A : Type}

/-- A cell: one slot of an existence, a column or an owner, or the clock. -/
inductive Cell (E C O : Type) where
  | ex (e : E) (k : Nat)
  | col (c : C) (k : Nat)
  | own (o : O) (k : Nat)
  | now

/-- The value of a cell. -/
inductive CVal where
  | ex (x : Ex)
  | col (n : Nat)
  | own (v : Option Nat)
  | now (n : Nat)
  deriving DecidableEq

/-- A state as a valuation of cells. -/
def cell (s : St E C O) : Cell E C O → CVal
  | .ex e k => .ex (s.ex e k)
  | .col c k => .col (s.col c k)
  | .own o k => .own (s.own o k)
  | .now => .now s.now

/-- Two states agree on the cells `X` holds. -/
def CAgree (X : Cell E C O → Prop) (s s' : St E C O) : Prop := ∀ x, X x → cell s x = cell s' x

theorem CAgree.mono {X Y : Cell E C O → Prop} {s s' : St E C O} (h : CAgree Y s s')
    (hxy : ∀ x, X x → Y x) : CAgree X s s' :=
  fun x hx => h x (hxy x hx)

/-! ## What a predicate reads, a cell at a time -/

/-- `term_cells_at`: the cells a term reads at the slots `sl`. -/
def termCells (sl : Nat → Nat) : Term E C O → Cell E C O → Prop
  | .col c (.param p), x => x = .col c (sl p)
  | .col c (.next p), x => x = .col c (sl p)
  | .col c (.bound _), x => ∃ k, x = .col c k
  | .own o (.param p), x => x = .own o (sl p)
  | .own o (.next p), x => x = .own o (sl p)
  | .own o (.bound _), x => ∃ k, x = .own o k
  | .now, x => x = .now
  | .index _ _, _ => False
  | .lit _, _ => False
  | .null, _ => False

/-- `pred_cells_at`: every term's cells, and every slot of each quantified entity's
existence. -/
def predCells (sl : Nat → Nat) : Pred E C O → Cell E C O → Prop
  | .cmp x _ y, c => termCells sl x c ∨ termCells sl y c
  | .inn x ys, c => termCells sl x c ∨ ∃ y ∈ ys, termCells sl y c
  | .calc _ xs, c => ∃ x ∈ xs, termCells sl x c
  | .not p, c => predCells sl p c
  | .and p q, c => predCells sl p c ∨ predCells sl q c
  | .or p q, c => predCells sl p c ∨ predCells sl q c
  | .all e p, c => (∃ k, c = .ex e k) ∨ predCells sl p c
  | .any e p, c => (∃ k, c = .ex e k) ∨ predCells sl p c
  | .count e p _ _, c => (∃ k, c = .ex e k) ∨ predCells sl p c
  | .total e p q _ xs _ ys, c => (∃ k, c = .ex e k) ∨ predCells sl p c ∨ predCells sl q c ∨
      (∃ x ∈ xs, termCells sl x c) ∨ ∃ y ∈ ys, termCells sl y c
  | .tt, _ => False
  | .ff, _ => False

section Agree

variable {s t s' t' : St E C O}

theorem CAgree.col {X : Cell E C O → Prop} (h : CAgree X s s') {c : C} {k : Nat}
    (hx : X (.col c k)) : s.col c k = s'.col c k := by
  have := h _ hx; simp only [cell] at this; exact CVal.col.inj this

theorem CAgree.own {X : Cell E C O → Prop} (h : CAgree X s s') {o : O} {k : Nat}
    (hx : X (.own o k)) : s.own o k = s'.own o k := by
  have := h _ hx; simp only [cell] at this; exact CVal.own.inj this

theorem CAgree.ex {X : Cell E C O → Prop} (h : CAgree X s s') {e : E} {k : Nat}
    (hx : X (.ex e k)) : s.ex e k = s'.ex e k := by
  have := h _ hx; simp only [cell] at this; exact CVal.ex.inj this

theorem CAgree.now {X : Cell E C O → Prop} (h : CAgree X s s') (hx : X .now) :
    s.now = s'.now := by
  have := h _ hx; simp only [cell] at this; exact CVal.now.inj this

/-- A term's value at the slots `sl` depends only on its cells, in the pre-state and in the
successor. -/
theorem tval_agree (sl : Nat → Nat) (env : List Nat) (x : Term E C O)
    (hs : CAgree (termCells sl x) s s') (ht : CAgree (termCells sl x) t t') :
    tval s t sl env x = tval s' t' sl env x := by
  cases x with
  | col c r =>
    cases r with
    | param p => simp only [tval, stOf, slotOf, hs.col (c := c) (k := sl p) rfl]
    | next p => simp only [tval, stOf, slotOf, ht.col (c := c) (k := sl p) rfl]
    | bound i =>
      simp only [tval, stOf, slotOf, hs.col (c := c) (k := (env[i]?).getD 0) ⟨_, rfl⟩]
  | own o r =>
    cases r with
    | param p => simp only [tval, stOf, slotOf, hs.own (o := o) (k := sl p) rfl]
    | next p => simp only [tval, stOf, slotOf, ht.own (o := o) (k := sl p) rfl]
    | bound i =>
      simp only [tval, stOf, slotOf, hs.own (o := o) (k := (env[i]?).getD 0) ⟨_, rfl⟩]
  | now => simp only [tval, hs.now (X := termCells sl .now) rfl]
  | index => rfl
  | lit => rfl
  | null => rfl

/-- **`Pred.eval_agree`**: a predicate's value at the slots `sl` depends only on the cells
`predCells sl` names, in the pre-state and in the successor. -/
theorem Pred.eval_agree (S : Sys K E C O A) (sl : Nat → Nat) :
    ∀ (φ : Pred E C O) (env : List Nat), CAgree (predCells sl φ) s s' →
      CAgree (predCells sl φ) t t' → S.eval s t sl env φ = S.eval s' t' sl env φ
  | .tt, _, _, _ => rfl
  | .ff, _, _, _ => rfl
  | .cmp x op y, env, hs, ht => by
    simp only [Sys.eval,
      tval_agree sl env x (hs.mono fun _ h => Or.inl h) (ht.mono fun _ h => Or.inl h),
      tval_agree sl env y (hs.mono fun _ h => Or.inr h) (ht.mono fun _ h => Or.inr h)]
  | .inn x ys, env, hs, ht => by
    simp only [Sys.eval,
      tval_agree sl env x (hs.mono fun _ h => Or.inl h) (ht.mono fun _ h => Or.inl h)]
    exact any_congr_mem fun y hy => by
      rw [tval_agree sl env y (hs.mono fun _ h => Or.inr ⟨y, hy, h⟩)
        (ht.mono fun _ h => Or.inr ⟨y, hy, h⟩)]
  | .calc f xs, env, hs, ht => by
    simp only [Sys.eval]
    exact congrArg f (List.map_congr_left fun x hx =>
      tval_agree sl env x (hs.mono fun _ h => ⟨x, hx, h⟩) (ht.mono fun _ h => ⟨x, hx, h⟩))
  | .not p, env, hs, ht => by
    simp only [Sys.eval, Pred.eval_agree S sl p env hs ht]
  | .and p q, env, hs, ht => by
    simp only [Sys.eval,
      Pred.eval_agree S sl p env (hs.mono fun _ h => Or.inl h) (ht.mono fun _ h => Or.inl h),
      Pred.eval_agree S sl q env (hs.mono fun _ h => Or.inr h) (ht.mono fun _ h => Or.inr h)]
  | .or p q, env, hs, ht => by
    simp only [Sys.eval,
      Pred.eval_agree S sl p env (hs.mono fun _ h => Or.inl h) (ht.mono fun _ h => Or.inl h),
      Pred.eval_agree S sl q env (hs.mono fun _ h => Or.inr h) (ht.mono fun _ h => Or.inr h)]
  | .all e p, env, hs, ht => by
    have hp := fun k => Pred.eval_agree S sl p (k :: env)
      (hs.mono fun _ h => Or.inr h) (ht.mono fun _ h => Or.inr h)
    have he : ∀ k, s.ex e k = s'.ex e k := fun k => hs.ex (Or.inl ⟨k, rfl⟩)
    simp only [Sys.eval, isPresent, he, hp]
  | .any e p, env, hs, ht => by
    have hp := fun k => Pred.eval_agree S sl p (k :: env)
      (hs.mono fun _ h => Or.inr h) (ht.mono fun _ h => Or.inr h)
    have he : ∀ k, s.ex e k = s'.ex e k := fun k => hs.ex (Or.inl ⟨k, rfl⟩)
    simp only [Sys.eval, isPresent, he, hp]
  | .count e p op m, env, hs, ht => by
    have hp := fun k => Pred.eval_agree S sl p (k :: env)
      (hs.mono fun _ h => Or.inr h) (ht.mono fun _ h => Or.inr h)
    have he : ∀ k, s.ex e k = s'.ex e k := fun k => hs.ex (Or.inl ⟨k, rfl⟩)
    simp only [Sys.eval, isPresent, he, hp]
  | .total e p q w xs f ys, env, hs, ht => by
    have hp := fun k => Pred.eval_agree S sl p (k :: env)
      (hs.mono fun _ h => .inr (.inl h)) (ht.mono fun _ h => .inr (.inl h))
    have hq := fun k => Pred.eval_agree S sl q (k :: env)
      (hs.mono fun _ h => .inr (.inr (.inl h))) (ht.mono fun _ h => .inr (.inr (.inl h)))
    have hx : ∀ k, xs.map (tval s t sl (k :: env)) = xs.map (tval s' t' sl (k :: env)) :=
      fun k => List.map_congr_left fun x hx => tval_agree sl (k :: env) x
      (hs.mono fun _ h => .inr (.inr (.inr (.inl ⟨x, hx, h⟩))))
      (ht.mono fun _ h => .inr (.inr (.inr (.inl ⟨x, hx, h⟩))))
    have hy : ys.map (tval s t sl env) = ys.map (tval s' t' sl env) :=
      List.map_congr_left fun y hy => tval_agree sl env y
      (hs.mono fun _ h => .inr (.inr (.inr (.inr ⟨y, hy, h⟩))))
      (ht.mono fun _ h => .inr (.inr (.inr (.inr ⟨y, hy, h⟩))))
    have he : ∀ k, s.ex e k = s'.ex e k := fun k => hs.ex (Or.inl ⟨k, rfl⟩)
    simp only [Sys.eval, isPresent, he, hp, hq, hx, hy]

end Agree

/-- A column cell a predicate reads is of a column `predRd` names. -/
theorem predCells_rd {sl : Nat → Nat} {c : C} {k : Nat} : ∀ φ : Pred E C O,
    predCells sl φ (.col c k) → Var.col c ∈ predRd φ := by
  have ht : ∀ x : Term E C O, termCells sl x (.col c k) → Var.col c ∈ termRd x := by
    intro x h
    cases x with
    | col c' r => cases r <;> simp_all [termCells, termRd]
    | own o r => cases r <;> simp_all [termCells]
    | _ => simp_all [termCells]
  intro φ
  induction φ with
  | tt | ff => exact fun h => h.elim
  | cmp x op y => exact fun h => List.mem_append.2 (h.imp (ht x) (ht y))
  | inn x ys =>
    exact fun h => List.mem_append.2 (h.imp (ht x) fun ⟨y, hy, h⟩ =>
      List.mem_flatMap.2 ⟨y, hy, ht y h⟩)
  | «calc» f xs => exact fun ⟨x, hx, h⟩ => List.mem_flatMap.2 ⟨x, hx, ht x h⟩
  | not p ih => exact ih
  | and p q ihp ihq | or p q ihp ihq => exact fun h => List.mem_append.2 (h.imp ihp ihq)
  | all e p ih | any e p ih | count e p op m ih =>
    exact fun h => List.mem_cons_of_mem _ (h.elim (fun ⟨_, h⟩ => nomatch h) ih)
  | total e p q w xs f ys ihp ihq =>
    intro h
    refine List.mem_cons_of_mem _ ?_
    rcases h with ⟨_, h⟩ | h | h | ⟨x, hx, h⟩ | ⟨y, hy, h⟩
    · exact nomatch h
    · exact List.mem_append_left _ (ihp h)
    · exact List.mem_append_right _ (List.mem_append_left _ (ihq h))
    · exact List.mem_append_right _ (List.mem_append_right _ (List.mem_append_left _
        (List.mem_flatMap.2 ⟨x, hx, ht x h⟩)))
    · exact List.mem_append_right _ (List.mem_append_right _ (List.mem_append_right _
        (List.mem_flatMap.2 ⟨y, hy, ht y h⟩)))

/-! ## One step at one binding -/

namespace Sys

variable (S : Sys K E C O A) [DecidableEq E] [DecidableEq C] [DecidableEq O]

/-- The value the step of `a` with `b` writes to a cell, `none` for a cell it leaves as it
is: the last effect that writes the cell, as `post` reads it. -/
def wmap (a : A) (b : Binding) (s : St E C O) : Cell E C O → Option CVal
  | .ex e k => (lastW (fun _ x => wex (S.params a) b.slot e k x) 0 (S.effs a)).map CVal.ex
  | .col c k => (lastW (fun i x => S.wcol (S.params a) b s i c k x) 0 (S.effs a)).map CVal.col
  | .own o k => (lastW (fun i x => S.wown (S.params a) b i o k x) 0 (S.effs a)).map CVal.own
  | .now => (lastW (fun _ x => wnow s x) 0 (S.effs a)).map CVal.now

/-- `post` writes `wmap` and keeps every other cell. -/
theorem post_wmap (a : A) (b : Binding) (s : St E C O) (x : Cell E C O) :
    cell (S.post a b s) x = (S.wmap a b s x).getD (cell s x) := by
  have getD_map : ∀ {α β : Type} (o : Option α) (f : α → β) (d : α),
      f (o.getD d) = (o.map f).getD (f d) := fun o f d => by cases o <;> rfl
  cases x <;> simp only [cell, post, wmap] <;> exact getD_map _ _ _

/-- The cells a step on every matching row reads: the existence of every row, every cell its match
reads, and the column and the amount at every slot. -/
def eachCells (sl : Nat → Nat) (c : C) (e : E) (m : Pred E C O) (amt : C) : Cell E C O → Prop :=
  fun x => (∃ k, x = .ex e k) ∨ (∃ k, x = .col c k) ∨ (∃ k, x = .col amt k) ∨ predCells sl m x

/-- Such a step writes the same to a row from two states that agree on those cells. -/
theorem wcol_each_agree {ps : List (Param E)} {b : Binding} {s s' : St E C O} {i : Nat} {c : C}
    {k : Nat} {c' : C} {e : E} {m : Pred E C O} {amt : C} {f : Nat → List Nat → Option Nat}
    (h : CAgree (eachCells b.slot c' e m amt) s s') :
    S.wcol ps b s i c k (.each c' e m amt f) = S.wcol ps b s' i c k (.each c' e m amt f) ∧
      S.eachRows s b.slot e m k = S.eachRows s' b.slot e m k ∧ s.col c' k = s'.col c' k ∧
      s.col amt = s'.col amt := by
  have hr : S.eachRows s b.slot e m k = S.eachRows s' b.slot e m k := by
    have hm : CAgree (predCells b.slot m) s s' := h.mono fun _ hx => .inr (.inr (.inr hx))
    have he : ∀ j, s.ex e j = s'.ex e j := fun j => h.ex (.inl ⟨j, rfl⟩)
    simp only [eachRows, isPresent, he, Pred.eval_agree S b.slot m _ hm hm]
  have hc : s.col c' k = s'.col c' k := h.col (.inr (.inl ⟨k, rfl⟩))
  have ha : s.col amt = s'.col amt := funext fun j => h.col (.inr (.inr (.inl ⟨j, rfl⟩)))
  refine ⟨?_, hr, hc, ha⟩
  simp only [wcol]
  by_cases hh : c' = c
  · subst hh
    simp only [hr, hc, ha]
  · simp only [hh, ↓reduceIte]

/-- `post` is pointwise on cells but for a step on every matching row: a cell's value after the
step depends only on its value before it, and, for a cell of a column such a step writes, on what
the step reads. -/
theorem post_cell (a : A) (b : Binding) {s s' : St E C O} {x : Cell E C O}
    (h : cell s x = cell s' x)
    (hx : ∀ c k e m amt f, x = .col c k → Eff.each c e m amt f ∈ S.effs a →
      CAgree (eachCells b.slot c e m amt) s s') :
    cell (S.post a b s) x = cell (S.post a b s') x := by
  cases x with
  | ex e k =>
    have he : s.ex e k = s'.ex e k := CVal.ex.inj h
    simp only [cell, post, he]
  | col c k =>
    have hc : s.col c k = s'.col c k := CVal.col.inj h
    simp only [cell, post, hc]
    congr 2
    refine lastW_congr _ 0 fun i x hi => ?_
    cases x with
    | each c' e m amt f =>
      by_cases hh : c' = c
      · subst hh
        exact (S.wcol_each_agree (hx c' k e m amt f rfl (List.mem_iff_getElem?.2 ⟨_, hi⟩))).1
      · simp only [wcol, hh, ↓reduceIte]
    | trans c' p arms =>
      simp only [wcol]
      by_cases hh : c' = c ∧ pent (S.params a) p = some (S.cent c) ∧ b.slot p = k
      · rw [ite_eq_left hh, ite_eq_left hh, hh.2.2, hc]
      · rw [ite_eq_right hh, ite_eq_right hh]
    | _ => simp only [wcol]
  | own o k =>
    have ho : s.own o k = s'.own o k := CVal.own.inj h
    simp only [cell, post, ho]
  | now =>
    have hn : s.now = s'.now := CVal.now.inj h
    have hw : ∀ x : Eff E C O, wnow s x = wnow s' x := fun x => by cases x <;> simp only [wnow, hn]
    simp only [cell, post, hn, hw]

/-- The cells a role reads at slot `k` (`step_cells`): a role that binds a present row reads
its slot's existence, `New` every slot of the existence up to its own, `Earlier` none. -/
def roleCells (q : Param E) (k : Nat) : Cell E C O → Prop := fun x =>
  match q.role with
  | .new => ∃ j ≤ k, x = .ex q.entity j
  | .earlier _ => False
  | _ => x = .ex q.entity k

/-- The cells an effect reads at the slots `sl`: a transition its own cell, a tick the clock. -/
def effCells (sl : Nat → Nat) : Eff E C O → Cell E C O → Prop
  | .trans c p _, x => x = .col c (sl p)
  | .each c e m amt _, x => eachCells sl c e m amt x
  | .tick, x => x = .now
  | _, _ => False

/-- **`step_cells`**: the cells one step of `a` at the slots `sl` reads. -/
def stepCells (a : A) (sl : Nat → Nat) : Cell E C O → Prop := fun x =>
  (∃ j q, (S.params a)[j]? = some q ∧ roleCells q (sl j) x) ∨
  (∃ φ ∈ S.guards a, predCells sl φ x) ∨
  (∃ e ∈ S.effs a, effCells sl e x)

variable {S}

omit [DecidableEq E] [DecidableEq C] [DecidableEq O] in
theorem roleOk_agree {s s' : St E C O} {q : Param E} {k : Nat}
    (h : CAgree (roleCells q k) s s') : roleOk s q.entity k q.role ↔ roleOk s' q.entity k q.role := by
  unfold roleOk
  cases hr : q.role with
  | new =>
    have he : ∀ j ≤ k, s.ex q.entity j = s'.ex q.entity j :=
      fun j hj => h.ex (by simp only [roleCells, hr]; exact ⟨j, hj, rfl⟩)
    simp only [Rows.cand, rows]
    constructor
    · rintro ⟨h0, hlt⟩
      exact ⟨(he k (Nat.le_refl _)) ▸ h0, fun j hj => (he j (Nat.le_of_lt hj)) ▸ hlt j hj⟩
    · rintro ⟨h0, hlt⟩
      exact ⟨(he k (Nat.le_refl _)).symm ▸ h0,
        fun j hj => (he j (Nat.le_of_lt hj)).symm ▸ hlt j hj⟩
  | earlier st => simp only [Rows.cand]
  | existing =>
    have he := h.ex (e := q.entity) (k := k) (by simp only [roleCells, hr])
    simp only [Rows.cand, rows, he]
  | parent =>
    have he := h.ex (e := q.entity) (k := k) (by simp only [roleCells, hr])
    simp only [Rows.cand, rows, he]
  | triggered =>
    have he := h.ex (e := q.entity) (k := k) (by simp only [roleCells, hr])
    simp only [Rows.cand, rows, he]

/-- The write map of a step at `b` depends only on `stepCells a b.slot`: a cell outside them
is written, if at all, from the binding alone. -/
theorem wmap_agree {a : A} {b : Binding} {s s' : St E C O}
    (h : CAgree (S.stepCells a b.slot) s s') : S.wmap a b s = S.wmap a b s' := by
  funext x
  cases x with
  | ex e k => rfl
  | own o k => rfl
  | col c k =>
    simp only [wmap]
    congr 1
    apply lastW_congr
    intro i x hx
    by_cases he : ∃ c' e m amt f, x = .each c' e m amt f
    · obtain ⟨c', e, m, amt, f, rfl⟩ := he
      exact (S.wcol_each_agree (h.mono fun y hy =>
        Or.inr (Or.inr ⟨_, List.mem_iff_getElem?.2 ⟨_, hx⟩, hy⟩))).1
    cases x <;> simp only [wcol]
    case each => exact absurd ⟨_, _, _, _, _, rfl⟩ he
    rename_i c' p arms
    by_cases hh : c' = c ∧ pent (S.params a) p = some (S.cent c) ∧ b.slot p = k
    · rw [ite_eq_left hh, ite_eq_left hh]
      have hmem : Eff.trans c' p arms ∈ S.effs a := List.mem_iff_getElem?.2 ⟨_, hx⟩
      have := h.col (c := c') (k := b.slot p)
        (Or.inr (Or.inr ⟨_, hmem, by simp only [effCells]⟩))
      rw [← hh.1, this]
    · rw [ite_eq_right hh, ite_eq_right hh]
  | now =>
    simp only [wmap]
    congr 1
    apply lastW_congr
    intro i x hx
    cases x <;> simp only [wnow]
    have hmem : Eff.tick ∈ S.effs a := List.mem_iff_getElem?.2 ⟨_, hx⟩
    rw [h.now (Or.inr (Or.inr ⟨_, hmem, by simp only [effCells]⟩))]

/-- **`Bound.local`**: `SymCert.Local` of the group `(a, sl)`. On two states that agree on
`stepCells a sl`, a step of `a` at the slots `sl`, with any choice, is enabled on both or on
neither, and writes the same values to the same cells (`wmap`, `post_wmap`). -/
theorem Bound.local (hb : S.Built) {a : A} {sl : Nat → Nat} {s s' : St E C O}
    (h : CAgree (S.stepCells a sl) s s') (ch : Nat → Option Nat) :
    (S.lts.step s (a, ⟨sl, ch⟩) (S.post a ⟨sl, ch⟩ s) ↔
      S.lts.step s' (a, ⟨sl, ch⟩) (S.post a ⟨sl, ch⟩ s')) ∧
    S.wmap a ⟨sl, ch⟩ s = S.wmap a ⟨sl, ch⟩ s' := by
  refine ⟨?_, wmap_agree h⟩
  have hbind : S.BindOk (S.params a) sl s ↔ S.BindOk (S.params a) sl s' := by
    unfold BindOk
    refine forall_congr' fun p => forall_congr' fun q => imp_congr_right fun hq =>
      and_congr_right fun _ => roleOk_agree (h.mono fun x hx => Or.inl ⟨p, q, hq, hx⟩)
  have hpicks : S.PicksOk (S.effs a) s ⟨sl, ch⟩ ↔ S.PicksOk (S.effs a) s' ⟨sl, ch⟩ := by
    unfold PicksOk
    refine forall_congr' fun i => forall_congr' fun x => imp_congr_right fun hx => ?_
    by_cases he : ∃ c' e m amt f, x = .each c' e m amt f
    · obtain ⟨c', e, m, amt, f, rfl⟩ := he
      have hq := fun k => S.wcol_each_agree (ps := S.params a) (b := ⟨sl, ch⟩) (i := i) (c := c')
        (k := k) (f := f) (h.mono fun y hy =>
          Or.inr (Or.inr ⟨_, List.mem_iff_getElem?.2 ⟨_, hx⟩, hy⟩))
      simp only [pickOk]
      exact forall_congr' fun k => by rw [(hq k).2.1, (hq k).2.2.1, (hq k).2.2.2]
    cases x <;> simp only [pickOk]
    case each => exact absurd ⟨_, _, _, _, _, rfl⟩ he
    rename_i c p arms
    have hmem : Eff.trans c p arms ∈ S.effs a := List.mem_iff_getElem?.2 ⟨_, hx⟩
    rw [h.col (c := c) (k := sl p) (Or.inr (Or.inr ⟨_, hmem, by simp only [effCells]⟩))]
  have hguard : ∀ φ ∈ S.guards a, S.eval s (S.post a ⟨sl, ch⟩ s) sl [] φ =
      S.eval s' (S.post a ⟨sl, ch⟩ s') sl [] φ := by
    intro φ hφ
    have hs : CAgree (predCells sl φ) s s' := h.mono fun x hx => Or.inr (Or.inl ⟨φ, hφ, hx⟩)
    cases hn : predNext φ with
    | false =>
      rw [S.eval_succ (t' := s) φ [] hn, S.eval_succ (s := s') (t' := s') φ [] hn]
      exact Pred.eval_agree S sl φ [] hs hs
    | true =>
      refine Pred.eval_agree S sl φ [] hs fun x hx => S.post_cell a ⟨sl, ch⟩ (hs x hx) ?_
      rintro c k e m amt f rfl hm
      exact absurd (predCells_rd φ hx) (hb.each_next a φ c e m amt f hφ hn hm)
  simp only [lts, and_true]
  rw [hbind, hpicks]
  refine and_congr_right fun _ => and_congr_right fun _ => ?_
  exact forall_congr' fun φ => imp_congr_right fun hφ => by rw [hguard φ hφ]

end Sys

/-! ## The refined relation is the cone system's -/

namespace Refine

variable (S : Sys K E C O A) [DecidableEq E] [DecidableEq C] [DecidableEq O]

/-- A group of the engine: an action whole (`none`), as `learn/reference.rs::Group::of` makes
it, or one binding of its parameters' slots (`some sl`), as `learn::per_binding` makes them. -/
abbrev Group (A : Type) := A × Option (Nat → Nat)

/-- The steps a group learns: every step of its action, or those at its slots. -/
def groupStep (g : Group A) (s t : St E C O) : Prop :=
  ∃ b : Binding, (g.2 = none ∨ g.2 = some b.slot) ∧ S.lts.step s (g.1, b) t

/-- The system the engine learns when `refine a` picks the actions given one group per
binding: the actions it leaves whole are one group each, the others one group per binding. -/
def refined (refine : A → Bool) : LTS (St E C O) (Group A) where
  init := S.Init
  step s g t := (refine g.1 = false ↔ g.2 = none) ∧ groupStep S g s t

/-- **`Refine.next_eq`**: the refined system's steps are the cone system's. -/
theorem next_eq (refine : A → Bool) (s t : St E C O) :
    (refined S refine).Next s t ↔ S.lts.Next s t := by
  constructor
  · rintro ⟨g, -, b, -, hst⟩
    exact ⟨_, hst⟩
  · rintro ⟨⟨a, b⟩, hst⟩
    cases hr : refine a with
    | false => exact ⟨(a, none), by simp [hr], b, Or.inl rfl, hst⟩
    | true => exact ⟨(a, some b.slot), by simp [hr], b, Or.inr rfl, hst⟩

/-- **`Refine.reach_eq`**: the refined system reaches what the cone system reaches. -/
theorem reach_eq (refine : A → Bool) (s : St E C O) :
    (refined S refine).Reach s ↔ S.lts.Reach s := by
  constructor
  · intro h
    induction h with
    | init hi => exact Reach.init hi
    | step _ hst ih =>
      obtain ⟨-, b, -, hb⟩ := hst
      exact Reach.step ih hb
  · intro h
    induction h with
    | init hi => exact Reach.init hi
    | @step u l v _ hst ih =>
      obtain ⟨g, hg⟩ := (next_eq S refine u v).2 ⟨l, hst⟩
      exact Reach.step ih hg

end Refine

end RdraIsh.SymAct
