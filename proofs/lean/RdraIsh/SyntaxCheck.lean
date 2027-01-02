import RdraIsh.SymActModel
import RdraIsh.SyntaxCert

/-!
# The check of a syntax certificate is sound

A certificate (`SyntaxCert.lean`) is a system of `SymActions.lean` with every class,
entity, column, owner and action a number. `Fits` says when a system `S` over any types is
the certificate's, read through numberings `fK`, `fE`, `fC`, `fO` and `fA`: the first four
are injective, and every field a certificate holds (`n`, `cls`, `pre`, `cent`, `cbase`,
`child`, `par`, `opt`, `obase`, `ostart`, and each action's parameters, guards and effects)
is the certificate's once renamed. The other fields (`creset`, `cany`, `cdom`) are free.

- `check_sound`: a system that fits a certificate `check` accepts meets `WF` and
  `Built`, the hypothesis of `SymActModel.lean`'s `local_` and `new_writes` (Theorem A8's
  syntax);
- `local_of_check`: so `local_` holds of its action model;
- `fits_sysOf`: the system `sysOf` read off a certificate fits it, with every numbering the
  identity, so `Fits` is not vacuous.
-/

namespace RdraIsh.SymAct

open SCert
open Act (Role Param)

variable {K E C O A : Type}

/-! ## Renaming into numbers -/

def Ref.raw : Ref → RRef
  | .param p => .param p
  | .next p => .next p
  | .bound i => .bound i

def Term.raw (fE : E → Nat) (fC : C → Nat) (fO : O → Nat) : Term E C O → RTerm
  | .col c r => .col (fC c) r.raw
  | .own o r => .own (fO o) r.raw
  | .index e r => .index (fE e) r.raw
  | .lit v => .lit v
  | .null => .null
  | .now => .now

def Op.raw : Op → ROp
  | .eq => .eq
  | .ne => .ne
  | .lt => .lt
  | .le => .le

def Pred.raw (fE : E → Nat) (fC : C → Nat) (fO : O → Nat) : Pred E C O → RPred
  | .tt => .tt
  | .ff => .ff
  | .cmp x op y => .cmp (x.raw fE fC fO) op.raw (y.raw fE fC fO)
  | .inn x ys => .inn (x.raw fE fC fO) (ys.map (Term.raw fE fC fO))
  | .calc _ xs => .calc (xs.map (Term.raw fE fC fO))
  | .not p => .not (Pred.raw fE fC fO p)
  | .and p q => .and (Pred.raw fE fC fO p) (Pred.raw fE fC fO q)
  | .or p q => .or (Pred.raw fE fC fO p) (Pred.raw fE fC fO q)
  | .all e p => .all (fE e) (Pred.raw fE fC fO p)
  | .any e p => .any (fE e) (Pred.raw fE fC fO p)
  | .count e p op m => .count (fE e) (Pred.raw fE fC fO p) op.raw m
  | .total e p q _ xs _ ys => .total (fE e) (Pred.raw fE fC fO p) (Pred.raw fE fC fO q)
      (xs.map (Term.raw fE fC fO)) (ys.map (Term.raw fE fC fO))

def Eff.raw (fE : E → Nat) (fC : C → Nat) (fO : O → Nat) : Eff E C O → REff
  | .create p => .create p
  | .delete p => .delete p
  | .setCol c p v => .setCol (fC c) p v
  | .copyCol c p q => .copyCol (fC c) p q
  | .setOwn o p q => .setOwn (fO o) p q
  | .setOwnLit o p v => .setOwnLit (fO o) p v
  | .chooseCol c p vs => .chooseCol (fC c) p vs
  | .chooseOwn o p vs => .chooseOwn (fO o) p vs
  | .trans c p arms => .trans (fC c) p arms
  | .each c e m amt _ => .each (fC c) (fE e) (m.raw fE fC fO) (fC amt)
  | .tick => .tick

def roleRaw : Role → RRole
  | .existing => .existing
  | .parent => .parent
  | .triggered => .triggered
  | .new => .new
  | .earlier st => .earlier st

def paramRaw (fE : E → Nat) (q : Param E) : Nat × RRole := (fE q.entity, roleRaw q.role)

def Start.raw : Start → RStart
  | .base => .base
  | .any => .any
  | .identity => .identity

/-- A system is a certificate's, read through the numberings. -/
structure Fits (d : Data) (S : Sys K E C O A) (fK : K → Nat) (fE : E → Nat) (fC : C → Nat)
    (fO : O → Nat) (fA : A → Nat) : Prop where
  inj_k : ∀ x y, fK x = fK y → x = y
  inj_e : ∀ x y, fE x = fE y → x = y
  inj_c : ∀ x y, fC x = fC y → x = y
  inj_o : ∀ x y, fO x = fO y → x = y
  n : ∀ κ, S.n κ = d.nOf (fK κ)
  cls : ∀ e, fK (S.cls e) = d.clsOf (fE e)
  pre : ∀ e, S.pre e = d.preOf (fE e)
  cent : ∀ c, fE (S.cent c) = d.centOf (fC c)
  cbase : ∀ c, S.cbase c = d.cbaseOf (fC c)
  child : ∀ o, fE (S.child o) = d.childOf (fO o)
  par : ∀ o, fE (S.par o) = d.parOf (fO o)
  opt : ∀ o, S.opt o = d.optOf (fO o)
  obase : ∀ o, S.obase o = d.obaseOf (fO o)
  ostart : ∀ o, (S.ostart o).raw = d.ostartOf (fO o)
  params : ∀ a, (S.params a).map (paramRaw fE) = d.paramsOf (fA a)
  guards : ∀ a, (S.guards a).map (Pred.raw fE fC fO) = d.guardsOf (fA a)
  effs : ∀ a, (S.effs a).map (Eff.raw fE fC fO) = d.effsOf (fA a)

/-! ## Lemmas on the renaming -/

theorem map_some_inj {α β : Type} {f : α → β} (hf : ∀ x y, f x = f y → x = y) {o : Option α}
    {x : α} (h : o.map f = some (f x)) : o = some x := by
  cases o with
  | none => simp at h
  | some y => simp only [Option.map_some, Option.some.injEq] at h; rw [hf _ _ h]

theorem lt_of_mem_getD {α : Type} {l : List (List α)} {i : Nat} {x : α} (h : x ∈ l.getD i []) :
    i < l.length := by
  rcases Nat.lt_or_ge i l.length with hi | hi
  · exact hi
  · rw [List.getD_eq_getElem?_getD, List.getElem?_eq_none_iff.2 hi] at h
    simp at h

theorem pent_raw (fE : E → Nat) (ps : List (Param E)) (p : Nat) :
    Data.pent (ps.map (paramRaw fE)) p = (pent ps p).map fE := by
  simp only [Data.pent, pent, List.getElem?_map, Option.map_map]
  rfl

theorem getElem_raw (fE : E → Nat) (ps : List (Param E)) (p : Nat) :
    (ps.map (paramRaw fE))[p]? = (ps[p]?).map (paramRaw fE) := List.getElem?_map

theorem refEnt_raw (fE : E → Nat) (ps : List (Param E)) (ctx : List E) (r : Ref) :
    Data.refEnt (ps.map (paramRaw fE)) (ctx.map fE) r.raw = (refEnt ps ctx r).map fE := by
  cases r <;> simp only [Ref.raw, Data.refEnt, refEnt, pent_raw, List.getElem?_map]

theorem mem_raw_eff {fE : E → Nat} {fC : C → Nat} {fO : O → Nat} {xs : List (Eff E C O)} {y : REff}
    (h : y ∈ xs.map (Eff.raw fE fC fO)) : ∃ x ∈ xs, x.raw fE fC fO = y := List.mem_map.1 h

namespace Fits

variable {d : Data} {S : Sys K E C O A} {fK : K → Nat} {fE : E → Nat} {fC : C → Nat}
  {fO : O → Nat} {fA : A → Nat}

/-! ## `WF` -/

theorem twf_of (F : Fits d S fK fE fC fO fA) (ps : List (Param E)) (ctx : List E)
    (t : Term E C O) (h : d.twf (ps.map (paramRaw fE)) (ctx.map fE) (t.raw fE fC fO) = true) :
    S.twf ps ctx t := by
  cases t with
  | col c r =>
    simp only [Term.raw, Data.twf, beq_iff_eq, refEnt_raw, ← F.cent] at h
    exact map_some_inj F.inj_e h
  | own o r =>
    simp only [Term.raw, Data.twf, beq_iff_eq, refEnt_raw, ← F.child] at h
    exact map_some_inj F.inj_e h
  | index e r =>
    simp only [Term.raw, Data.twf, beq_iff_eq, refEnt_raw] at h
    exact map_some_inj F.inj_e h
  | lit => trivial
  | null => trivial
  | now => trivial

theorem pwf_of (F : Fits d S fK fE fC fO fA) (ps : List (Param E)) :
    ∀ (ctx : List E) (φ : Pred E C O),
      d.pwf (ps.map (paramRaw fE)) (ctx.map fE) (φ.raw fE fC fO) = true → S.pwf ps ctx φ
  | _, .tt, _ => trivial
  | _, .ff, _ => trivial
  | ctx, .cmp x _ y, h => by
    simp only [Pred.raw, Data.pwf, Bool.and_eq_true] at h
    exact ⟨F.twf_of ps ctx x h.1, F.twf_of ps ctx y h.2⟩
  | ctx, .inn x ys, h => by
    simp only [Pred.raw, Data.pwf, Bool.and_eq_true] at h
    exact ⟨F.twf_of ps ctx x h.1, fun y hy =>
      F.twf_of ps ctx y (List.all_eq_true.1 h.2 _ (List.mem_map.2 ⟨y, hy, rfl⟩))⟩
  | ctx, .calc _ xs, h => by
    simp only [Pred.raw, Data.pwf] at h
    exact fun x hx => F.twf_of ps ctx x (List.all_eq_true.1 h _ (List.mem_map.2 ⟨x, hx, rfl⟩))
  | ctx, .not p, h => by
    simp only [Pred.raw, Data.pwf] at h
    exact F.pwf_of ps ctx p h
  | ctx, .and p q, h => by
    simp only [Pred.raw, Data.pwf, Bool.and_eq_true] at h
    exact ⟨F.pwf_of ps ctx p h.1, F.pwf_of ps ctx q h.2⟩
  | ctx, .or p q, h => by
    simp only [Pred.raw, Data.pwf, Bool.and_eq_true] at h
    exact ⟨F.pwf_of ps ctx p h.1, F.pwf_of ps ctx q h.2⟩
  | ctx, .all e p, h => by
    simp only [Pred.raw, Data.pwf] at h
    exact F.pwf_of ps (e :: ctx) p h
  | ctx, .any e p, h => by
    simp only [Pred.raw, Data.pwf] at h
    exact F.pwf_of ps (e :: ctx) p h
  | ctx, .count e p _ _, h => by
    simp only [Pred.raw, Data.pwf] at h
    exact F.pwf_of ps (e :: ctx) p h
  | ctx, .total e p q _ xs _ ys, h => by
    simp only [Pred.raw, Data.pwf, Bool.and_eq_true] at h
    exact ⟨F.pwf_of ps (e :: ctx) p h.1, F.pwf_of ps (e :: ctx) q h.2.1,
      fun x hx => F.twf_of ps (e :: ctx) x
        (List.all_eq_true.1 h.2.2.1 _ (List.mem_map.2 ⟨x, hx, rfl⟩)),
      fun y hy => F.twf_of ps ctx y
        (List.all_eq_true.1 h.2.2.2 _ (List.mem_map.2 ⟨y, hy, rfl⟩))⟩

theorem ewf_of (F : Fits d S fK fE fC fO fA) (ps : List (Param E)) (x : Eff E C O)
    (h : d.ewf (ps.map (paramRaw fE)) (x.raw fE fC fO) = true) : S.ewf ps x := by
  by_cases he : ∃ c e m amt f, x = .each c e m amt f
  · obtain ⟨c, e, m, amt, f, rfl⟩ := he
    simp only [Eff.raw, Data.ewf, Bool.and_eq_true, beq_iff_eq, ← F.cent] at h
    exact ⟨F.pwf_of ps [S.cent c, e] m h.1, F.inj_e _ _ h.2⟩
  cases x <;> simp only [Eff.raw, Data.ewf, beq_iff_eq, pent_raw, ← F.cent, ← F.child,
    Option.isSome_map, Option.isSome_iff_ne_none] at h
  all_goals first
    | exact map_some_inj F.inj_e h
    | exact h
    | trivial
    | exact absurd ⟨_, _, _, _, _, rfl⟩ he

/-- The action of `a` is in range when it has a guard, an effect or a parameter. -/
theorem wf_of (F : Fits d S fK fE fC fO fA) (hg : d.checkWfGuards = true)
    (he : d.checkWfEffs = true) : S.WF where
  guards a φ hφ := by
    have hm : φ.raw fE fC fO ∈ d.guardsOf (fA a) := F.guards a ▸ List.mem_map.2 ⟨φ, hφ, rfl⟩
    have := List.all_eq_true.1 (List.all_eq_true.1 hg (fA a)
      (List.mem_range.2 (lt_of_mem_getD hm))) _ hm
    rw [← F.params a] at this
    exact F.pwf_of (S.params a) [] φ this
  effs a x hx := by
    have hm : x.raw fE fC fO ∈ d.effsOf (fA a) := F.effs a ▸ List.mem_map.2 ⟨x, hx, rfl⟩
    have := List.all_eq_true.1 (List.all_eq_true.1 he (fA a)
      (List.mem_range.2 (lt_of_mem_getD hm))) _ hm
    rw [← F.params a] at this
    exact F.ewf_of (S.params a) x this

/-! ## `Built` -/

theorem isMark_raw {φ : Pred E C O} {e p : Nat}
    (h : d.isMark e p (φ.raw fE fC fO) = true) :
    ∃ m k, φ = .cmp (.col m (.param p)) .eq (.lit k) ∧ d.centOf (fC m) = e ∧
      d.cbaseOf (fC m) ≠ k := by
  cases φ with
  | cmp x op y =>
    cases x with
    | col m r =>
      cases r with
      | param p' =>
        cases op <;> cases y <;>
          simp only [Pred.raw, Term.raw, Ref.raw, Op.raw, Data.isMark, Bool.and_eq_true,
            beq_iff_eq, bne_iff_ne, ne_eq, Bool.false_eq_true] at h
        obtain ⟨⟨rfl, h1⟩, h2⟩ := h
        exact ⟨m, _, rfl, h1, h2⟩
      | next => cases op <;> cases y <;> simp [Pred.raw, Term.raw, Ref.raw, Data.isMark] at h
      | bound => cases op <;> cases y <;> simp [Pred.raw, Term.raw, Ref.raw, Data.isMark] at h
    | _ => cases op <;> cases y <;> simp [Pred.raw, Term.raw, Data.isMark] at h
  | _ => simp [Pred.raw, Data.isMark] at h

theorem termNext_raw (x : Term E C O) : Data.termNext (x.raw fE fC fO) = termNext x := by
  cases x with
  | col _ r => cases r <;> rfl
  | own _ r => cases r <;> rfl
  | index _ r => cases r <;> rfl
  | _ => rfl

theorem predNext_raw : ∀ φ : Pred E C O, Data.predNext (φ.raw fE fC fO) = predNext φ
  | .tt => rfl
  | .ff => rfl
  | .cmp x _ y => by simp only [Pred.raw, Data.predNext, predNext, termNext_raw]
  | .inn x ys => by
    simp only [Pred.raw, Data.predNext, predNext, termNext_raw, List.any_map]
    congr 1
    exact any_congr_mem fun y _ => termNext_raw y
  | .calc _ xs => by
    simp only [Pred.raw, Data.predNext, predNext, List.any_map]
    exact any_congr_mem fun y _ => termNext_raw y
  | .not p => predNext_raw p
  | .and p q => by simp only [Pred.raw, Data.predNext, predNext, predNext_raw p, predNext_raw q]
  | .or p q => by simp only [Pred.raw, Data.predNext, predNext, predNext_raw p, predNext_raw q]
  | .all _ p => predNext_raw p
  | .any _ p => predNext_raw p
  | .count _ p _ _ => predNext_raw p
  | .total _ p q _ xs _ ys => by
    have hs : ∀ zs : List (Term E C O),
        (zs.map (Term.raw fE fC fO)).any Data.termNext = zs.any termNext := fun zs => by
      rw [List.any_map]
      exact any_congr_mem fun z _ => termNext_raw z
    simp only [Pred.raw, Data.predNext, predNext, predNext_raw p, predNext_raw q, hs]

theorem termCol_raw {c : C} {x : Term E C O} (h : Var.col c ∈ termRd x) :
    Data.termCol (fC c) (x.raw fE fC fO) = true := by
  cases x <;> simp_all [termRd, Term.raw, Data.termCol]

theorem predCol_raw {c : C} : ∀ φ : Pred E C O, Var.col c ∈ predRd φ →
    Data.predCol (fC c) (φ.raw fE fC fO) = true
  | .tt, h => by simp [predRd] at h
  | .ff, h => by simp [predRd] at h
  | .cmp x _ y, h => by
    simp only [Pred.raw, Data.predCol, Bool.or_eq_true]
    rcases List.mem_append.1 h with h | h
    · exact .inl (termCol_raw h)
    · exact .inr (termCol_raw h)
  | .inn x ys, h => by
    simp only [Pred.raw, Data.predCol, Bool.or_eq_true]
    rcases List.mem_append.1 h with h | h
    · exact .inl (termCol_raw h)
    · obtain ⟨y, hy, h⟩ := List.mem_flatMap.1 h
      exact .inr (List.any_eq_true.2 ⟨_, List.mem_map.2 ⟨y, hy, rfl⟩, termCol_raw h⟩)
  | .calc _ xs, h => by
    obtain ⟨y, hy, h⟩ := List.mem_flatMap.1 h
    exact List.any_eq_true.2 ⟨_, List.mem_map.2 ⟨y, hy, rfl⟩, termCol_raw h⟩
  | .not p, h => predCol_raw p h
  | .and p q, h => by
    simp only [Pred.raw, Data.predCol, Bool.or_eq_true]
    exact (List.mem_append.1 h).imp (predCol_raw p) (predCol_raw q)
  | .or p q, h => by
    simp only [Pred.raw, Data.predCol, Bool.or_eq_true]
    exact (List.mem_append.1 h).imp (predCol_raw p) (predCol_raw q)
  | .all _ p, h => predCol_raw p (by simpa [predRd] using h)
  | .any _ p, h => predCol_raw p (by simpa [predRd] using h)
  | .count _ p _ _, h => predCol_raw p (by simpa [predRd] using h)
  | .total _ p q _ xs _ ys, h => by
    have hs : ∀ zs : List (Term E C O), Var.col c ∈ zs.flatMap termRd →
        (zs.map (Term.raw fE fC fO)).any (Data.termCol (fC c)) = true := fun zs h => by
      obtain ⟨z, hz, h⟩ := List.mem_flatMap.1 h
      exact List.any_eq_true.2 ⟨_, List.mem_map.2 ⟨z, hz, rfl⟩, termCol_raw h⟩
    have h : Var.col c ∈ predRd p ++ (predRd q ++ (xs.flatMap termRd ++ ys.flatMap termRd)) := by
      simpa [predRd] using h
    simp only [Pred.raw, Data.predCol, Bool.or_eq_true]
    exact (List.mem_append.1 h).imp (predCol_raw p) fun h =>
      (List.mem_append.1 h).imp (predCol_raw q) fun h => (List.mem_append.1 h).imp (hs xs) (hs ys)

theorem built_of (F : Fits d S fK fE fC fO fA) (hn : d.checkNewCreate = true)
    (hm : d.checkEarlierMark = true) (hx : d.checkEachNext = true) : S.Built where
  new_create a p q hq hr := by
    have hq' : (d.paramsOf (fA a))[p]? = some (fE q.entity, RRole.new) := by
      rw [← F.params a, getElem_raw, hq]; simp [paramRaw, hr, roleRaw]
    have hmem : (fE q.entity, RRole.new) ∈ d.paramsOf (fA a) := List.mem_of_getElem? hq'
    have hp : p < (d.paramsOf (fA a)).length := by
      rcases Nat.lt_or_ge p (d.paramsOf (fA a)).length with h | h
      · exact h
      · rw [List.getElem?_eq_none_iff.2 h] at hq'; cases hq'
    have := List.all_eq_true.1 (List.all_eq_true.1 hn (fA a)
      (List.mem_range.2 (lt_of_mem_getD hmem))) p (List.mem_range.2 hp)
    rw [hq'] at this
    simp only [List.contains_iff_mem, ← F.effs a] at this
    obtain ⟨x, hx, hxr⟩ := mem_raw_eff this
    cases x <;> simp only [Eff.raw, reduceCtorEq, REff.create.injEq] at hxr
    rw [← hxr]; exact hx
  earlier_mark a p q st hq hr := by
    have hq' : (d.paramsOf (fA a))[p]? = some (fE q.entity, RRole.earlier st) := by
      rw [← F.params a, getElem_raw, hq]; simp [paramRaw, hr, roleRaw]
    have hmem : (fE q.entity, RRole.earlier st) ∈ d.paramsOf (fA a) := List.mem_of_getElem? hq'
    have hp : p < (d.paramsOf (fA a)).length := by
      rcases Nat.lt_or_ge p (d.paramsOf (fA a)).length with h | h
      · exact h
      · rw [List.getElem?_eq_none_iff.2 h] at hq'; cases hq'
    have := List.all_eq_true.1 (List.all_eq_true.1 hm (fA a)
      (List.mem_range.2 (lt_of_mem_getD hmem))) p (List.mem_range.2 hp)
    rw [hq'] at this
    simp only [List.any_eq_true, ← F.guards a, List.mem_map] at this
    obtain ⟨_, ⟨φ, hφ, rfl⟩, hk⟩ := this
    obtain ⟨m, k, rfl, h1, h2⟩ := isMark_raw hk
    refine ⟨m, k, hφ, F.inj_e _ _ (by rw [F.cent, h1]), ?_⟩
    rw [F.cbase]; exact h2
  each_next a φ c e m amt f hφ hnx hef hrd := by
    have he : REff.each (fC c) (fE e) (m.raw fE fC fO) (fC amt) ∈ d.effsOf (fA a) :=
      F.effs a ▸ List.mem_map.2 ⟨_, hef, rfl⟩
    have hg : φ.raw fE fC fO ∈ d.guardsOf (fA a) := F.guards a ▸ List.mem_map.2 ⟨φ, hφ, rfl⟩
    have := List.all_eq_true.1 (List.all_eq_true.1 hx (fA a)
      (List.mem_range.2 (lt_of_mem_getD he))) _ he
    have := List.all_eq_true.1 this _ hg
    simp [predNext_raw, hnx, predCol_raw φ hrd] at this

/-- **The check is sound**: a system that fits a certificate `check` accepts meets `WF`
and `Built`. -/
theorem check_sound (F : Fits d S fK fE fC fO fA) (h : d.check = true) :
    S.WF ∧ S.Built := by
  simp only [Data.check, Bool.and_eq_true] at h
  obtain ⟨⟨⟨⟨⟨⟨-, -⟩, hg⟩, he⟩, hn⟩, hm⟩, hx⟩ := h
  exact ⟨F.wf_of hg he, F.built_of hn hm hx⟩

/-- So `local_` holds of the system's action model: the read and write sets computed from
the syntax bound what its guards and effects look at (Theorem A8's `Local`). -/
theorem local_of_check [DecidableEq E] [DecidableEq C] [DecidableEq O] {LE : List E}
    {LC : List C} {LO : List O} {LA : List A} {hE : ∀ e, e ∈ LE} {hC : ∀ c, c ∈ LC}
    {hO : ∀ o, o ∈ LO} {hA : ∀ a, a ∈ LA} (F : Fits d S fK fE fC fO fA) (h : d.check = true) :
    Act.Local (S.model LE LC LO LA hE hC hO hA) :=
  Sys.local_ (F.check_sound h).2

end Fits

/-! ## A system that fits: the certificate read back -/

def cookRef : RRef → Ref
  | .param p => .param p
  | .next p => .next p
  | .bound i => .bound i

def cookTerm : RTerm → Term Nat Nat Nat
  | .col c r => .col c (cookRef r)
  | .own o r => .own o (cookRef r)
  | .index e r => .index e (cookRef r)
  | .lit v => .lit v
  | .null => .null
  | .now => .now

def cookOp : ROp → Op
  | .eq => .eq
  | .ne => .ne
  | .lt => .lt
  | .le => .le

def cookPred : RPred → Pred Nat Nat Nat
  | .tt => .tt
  | .ff => .ff
  | .cmp x op y => .cmp (cookTerm x) (cookOp op) (cookTerm y)
  | .inn x ys => .inn (cookTerm x) (ys.map cookTerm)
  | .calc xs => .calc (fun _ => false) (xs.map cookTerm)
  | .not p => .not (cookPred p)
  | .and p q => .and (cookPred p) (cookPred q)
  | .or p q => .or (cookPred p) (cookPred q)
  | .all e p => .all e (cookPred p)
  | .any e p => .any e (cookPred p)
  | .count e p op m => .count e (cookPred p) (cookOp op) m
  | .total e p q xs ys => .total e (cookPred p) (cookPred q) (fun _ _ _ => 0) (xs.map cookTerm)
      (fun _ _ => false) (ys.map cookTerm)

def cookEff : REff → Eff Nat Nat Nat
  | .create p => .create p
  | .delete p => .delete p
  | .setCol c p v => .setCol c p v
  | .copyCol c p q => .copyCol c p q
  | .setOwn o p q => .setOwn o p q
  | .setOwnLit o p v => .setOwnLit o p v
  | .chooseCol c p vs => .chooseCol c p vs
  | .chooseOwn o p vs => .chooseOwn o p vs
  | .trans c p arms => .trans c p arms
  | .each c e m amt => .each c e (cookPred m) amt (fun _ _ => none)
  | .tick => .tick

def cookRole : RRole → Role
  | .existing => .existing
  | .parent => .parent
  | .triggered => .triggered
  | .new => .new
  | .earlier st => .earlier st

def cookStart : RStart → Start
  | .base => .base
  | .any => .any
  | .identity => .identity

/-- The system a certificate names, over numbers. `creset`, `cany` and `cdom`, which a
certificate does not hold, are set to every column reset, base start, no values. -/
def sysOf (d : Data) : Sys Nat Nat Nat Nat Nat where
  n := d.nOf
  cls := d.clsOf
  pre := d.preOf
  cent := d.centOf
  cbase := d.cbaseOf
  creset _ := true
  cany _ := false
  cdom _ := 0
  child := d.childOf
  par := d.parOf
  opt := d.optOf
  obase := d.obaseOf
  ostart o := cookStart (d.ostartOf o)
  params a := (d.paramsOf a).map fun q => ⟨q.1, cookRole q.2⟩
  guards a := (d.guardsOf a).map cookPred
  effs a := (d.effsOf a).map cookEff

theorem raw_cookTerm (x : RTerm) : (cookTerm x).raw id id id = x := by
  cases x with
  | col _ r => cases r <;> rfl
  | own _ r => cases r <;> rfl
  | index _ r => cases r <;> rfl
  | _ => rfl

theorem raw_cookOp (op : ROp) : (cookOp op).raw = op := by cases op <;> rfl

theorem raw_cookPred : ∀ φ : RPred, (cookPred φ).raw id id id = φ
  | .tt => rfl
  | .ff => rfl
  | .cmp x op y => by simp only [cookPred, Pred.raw, raw_cookTerm, raw_cookOp]
  | .inn x ys => by
    simp only [cookPred, Pred.raw, raw_cookTerm, List.map_map]
    congr 1
    conv => rhs; rw [← List.map_id ys]
    exact List.map_congr_left fun y _ => raw_cookTerm y
  | .calc xs => by
    simp only [cookPred, Pred.raw, List.map_map]
    congr 1
    conv => rhs; rw [← List.map_id xs]
    exact List.map_congr_left fun x _ => raw_cookTerm x
  | .not p => by simp only [cookPred, Pred.raw, raw_cookPred p]
  | .and p q => by simp only [cookPred, Pred.raw, raw_cookPred p, raw_cookPred q]
  | .or p q => by simp only [cookPred, Pred.raw, raw_cookPred p, raw_cookPred q]
  | .all e p => by simp only [cookPred, Pred.raw, raw_cookPred p]; rfl
  | .any e p => by simp only [cookPred, Pred.raw, raw_cookPred p]; rfl
  | .count e p op m => by simp only [cookPred, Pred.raw, raw_cookPred p, raw_cookOp]; rfl
  | .total e p q xs ys => by
    have hs : ∀ zs : List RTerm, (zs.map cookTerm).map (Term.raw id id id) = zs := fun zs => by
      rw [List.map_map]
      conv => rhs; rw [← List.map_id zs]
      exact List.map_congr_left fun z _ => raw_cookTerm z
    simp only [cookPred, Pred.raw, raw_cookPred p, raw_cookPred q, hs]; rfl

theorem raw_cookEff (x : REff) : (cookEff x).raw id id id = x := by
  cases x with
  | each c e m amt => simp only [cookEff, Eff.raw, raw_cookPred, id]
  | _ => rfl

theorem raw_cookStart (x : RStart) : (cookStart x).raw = x := by cases x <;> rfl

theorem raw_cookRole (r : RRole) : roleRaw (cookRole r) = r := by cases r <;> rfl

/-- **`Fits` is not vacuous**: a certificate's own system fits it. -/
theorem fits_sysOf (d : Data) : Fits d (sysOf d) id id id id id where
  inj_k _ _ h := h
  inj_e _ _ h := h
  inj_c _ _ h := h
  inj_o _ _ h := h
  n _ := rfl
  cls _ := rfl
  pre _ := rfl
  cent _ := rfl
  cbase _ := rfl
  child _ := rfl
  par _ := rfl
  opt _ := rfl
  obase _ := rfl
  ostart _ := raw_cookStart _
  params a := by
    simp only [sysOf, List.map_map, id]
    conv => rhs; rw [← List.map_id (d.paramsOf a)]
    exact List.map_congr_left fun q _ => by simp [paramRaw, raw_cookRole]
  guards a := by
    simp only [sysOf, List.map_map, id]
    conv => rhs; rw [← List.map_id (d.guardsOf a)]
    exact List.map_congr_left fun φ _ => raw_cookPred φ
  effs a := by
    simp only [sysOf, List.map_map, id]
    conv => rhs; rw [← List.map_id (d.effsOf a)]
    exact List.map_congr_left fun x _ => raw_cookEff x

end RdraIsh.SymAct
