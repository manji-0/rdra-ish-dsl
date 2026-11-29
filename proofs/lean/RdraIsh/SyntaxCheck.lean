import RdraIsh.SymActModel
import RdraIsh.SyntaxCert

/-!
# The check of a syntax certificate is sound

A certificate (`SyntaxCert.lean`) is a system of `SymActions.lean` with every class,
entity, column, owner and action a number. `Fits` says when a system `S` over any types is
the certificate's, read through numberings `fK`, `fE`, `fC`, `fO` and `fA`: the first four
are injective, and every field the hypotheses read (`n`, `moves`, `cls`, `pre`, `cent`,
`cbase`, `child`, `par`, `opt`, `obase`, `ostart`, and each action's parameters, guards and
effects) is the certificate's once renamed. The other fields (`creset`, `cany`, `cdom`)
are free.

- `check_sound`: a system that fits a certificate `check` accepts meets `WF`, `Built` and
  `Hyp`, the hypotheses of `SymActModel.lean`'s `local_`, `shape` and `new_writes`
  (Theorem A8's syntax) and of `SymActions.lean`'s `symOn` (Theorem A18);
- `local_of_check`: so `local_` holds of its action model;
- `fits_sysOf`: the system `sysOf` read off a certificate fits it, with every numbering the
  identity, so `Fits` is not vacuous.

`SymFix.lean::hyp_fix` carries `Hyp` to a group that leaves out more classes (A20).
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
  | .not p => .not (Pred.raw fE fC fO p)
  | .and p q => .and (Pred.raw fE fC fO p) (Pred.raw fE fC fO q)
  | .or p q => .or (Pred.raw fE fC fO p) (Pred.raw fE fC fO q)
  | .all e p => .all (fE e) (Pred.raw fE fC fO p)
  | .any e p => .any (fE e) (Pred.raw fE fC fO p)
  | .count e p op m => .count (fE e) (Pred.raw fE fC fO p) op.raw m

def Eff.raw (fC : C → Nat) (fO : O → Nat) : Eff C O → REff
  | .create p => .create p
  | .delete p => .delete p
  | .setCol c p v => .setCol (fC c) p v
  | .copyCol c p q => .copyCol (fC c) p q
  | .setOwn o p q => .setOwn (fO o) p q
  | .setOwnLit o p v => .setOwnLit (fO o) p v
  | .chooseCol c p vs => .chooseCol (fC c) p vs
  | .chooseOwn o p vs => .chooseOwn (fO o) p vs
  | .trans c p arms => .trans (fC c) p arms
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
  moves : ∀ κ, S.moves κ = d.movesOf (fK κ)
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
  effs : ∀ a, (S.effs a).map (Eff.raw fC fO) = d.effsOf (fA a)

/-! ## Lemmas on the renaming -/

theorem map_some_inj {α β : Type} {f : α → β} (hf : ∀ x y, f x = f y → x = y) {o : Option α}
    {x : α} (h : o.map f = some (f x)) : o = some x := by
  cases o with
  | none => simp at h
  | some y => simp only [Option.map_some, Option.some.injEq] at h; rw [hf _ _ h]

theorem map_eq_iff {α β : Type} {f : α → β} (hf : ∀ x y, f x = f y → x = y)
    {a b : Option α} : a.map f = b.map f ↔ a = b := by
  constructor
  · intro h
    cases a <;> cases b <;> simp only [Option.map_some, Option.map_none, reduceCtorEq,
      Option.some.injEq] at h ⊢
    exact hf _ _ h
  · rintro rfl; rfl

theorem lt_of_mem_getD {α : Type} {l : List (List α)} {i : Nat} {x : α} (h : x ∈ l.getD i []) :
    i < l.length := by
  rcases Nat.lt_or_ge i l.length with hi | hi
  · exact hi
  · rw [List.getD_eq_getElem?_getD, List.getElem?_eq_none_iff.2 hi] at h
    simp at h

theorem getD_mem {α : Type} {l : List (List α)} {i : Nat} {x : α} (h : x ∈ l.getD i []) :
    ∃ r ∈ l, x ∈ r := by
  rw [List.getD_eq_getElem?_getD] at h
  cases hg : l[i]? with
  | none => simp [hg] at h
  | some r => simp [hg] at h; exact ⟨r, List.mem_of_getElem? hg, h⟩

theorem pent_raw (fE : E → Nat) (ps : List (Param E)) (p : Nat) :
    Data.pent (ps.map (paramRaw fE)) p = (pent ps p).map fE := by
  simp only [Data.pent, pent, List.getElem?_map, Option.map_map]
  rfl

theorem getElem_raw (fE : E → Nat) (ps : List (Param E)) (p : Nat) :
    (ps.map (paramRaw fE))[p]? = (ps[p]?).map (paramRaw fE) := List.getElem?_map

theorem refEnt_raw (fE : E → Nat) (ps : List (Param E)) (ctx : List E) (r : Ref) :
    Data.refEnt (ps.map (paramRaw fE)) (ctx.map fE) r.raw = (refEnt ps ctx r).map fE := by
  cases r <;> simp only [Ref.raw, Data.refEnt, refEnt, pent_raw, List.getElem?_map]

theorem roleRaw_new {r : Role} : roleRaw r = .new ↔ r = .new := by
  cases r <;> simp [roleRaw]

theorem raw_eq_null {fE : E → Nat} {fC : C → Nat} {fO : O → Nat} {x : Term E C O} :
    x.raw fE fC fO = .null ↔ x = .null := by
  cases x <;> simp [Term.raw]

theorem eqNe_raw {op : Op} : op.raw.eqNe = true ↔ op = .eq ∨ op = .ne := by
  cases op <;> simp [Op.raw, ROp.eqNe]

theorem start_raw {s : Start} {t : Start} : s.raw = t.raw ↔ s = t := by
  cases s <;> cases t <;> simp [Start.raw]

theorem mem_raw_eff {fC : C → Nat} {fO : O → Nat} {xs : List (Eff C O)} {y : REff}
    (h : y ∈ xs.map (Eff.raw fC fO)) : ∃ x ∈ xs, x.raw fC fO = y := List.mem_map.1 h

namespace Fits

variable {d : Data} {S : Sys K E C O A} {fK : K → Nat} {fE : E → Nat} {fC : C → Nat}
  {fO : O → Nat} {fA : A → Nat}

theorem clsOf_eq (F : Fits d S fK fE fC fO fA) (e : E) : d.clsOf (fE e) = fK (S.cls e) :=
  (F.cls e).symm

theorem pcls_eq (F : Fits d S fK fE fC fO fA) (o : O) :
    d.pcls (fO o) = fK (S.cls (S.par o)) := by
  rw [Data.pcls, ← F.par, F.clsOf_eq]

theorem movesOf_eq (F : Fits d S fK fE fC fO fA) (κ : K) : d.movesOf (fK κ) = S.moves κ :=
  (F.moves κ).symm

theorem tcls_raw (F : Fits d S fK fE fC fO fA) (x : Term E C O) :
    d.tcls (x.raw fE fC fO) = (S.tcls x).map fK := by
  cases x <;> simp [Term.raw, Data.tcls, Sys.tcls, ← F.par, F.clsOf_eq]

theorem ecl_raw (F : Fits d S fK fE fC fO fA) (x : Term E C O) :
    d.ecl (x.raw fE fC fO) = (S.ecl x).map fK := by
  unfold Data.ecl Sys.ecl
  rw [F.tcls_raw]
  cases S.tcls x with
  | none => rfl
  | some κ =>
    simp only [Option.map_some, F.movesOf_eq]
    cases S.moves κ <;> rfl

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

theorem ewf_of (F : Fits d S fK fE fC fO fA) (ps : List (Param E)) (x : Eff C O)
    (h : d.ewf (ps.map (paramRaw fE)) (x.raw fC fO) = true) : S.ewf ps x := by
  cases x <;> simp only [Eff.raw, Data.ewf, beq_iff_eq, pent_raw, ← F.cent, ← F.child,
    Option.isSome_map, Option.isSome_iff_ne_none] at h
  all_goals first
    | exact map_some_inj F.inj_e h
    | exact h
    | trivial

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
    have hm : x.raw fC fO ∈ d.effsOf (fA a) := F.effs a ▸ List.mem_map.2 ⟨x, hx, rfl⟩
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

theorem built_of (F : Fits d S fK fE fC fO fA) (hn : d.checkNewCreate = true)
    (hm : d.checkEarlierMark = true) : S.Built where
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

/-! ## `Hyp` -/

theorem g1_of (F : Fits d S fK fE fC fO fA) :
    ∀ φ : Pred E C O, d.g1 (φ.raw fE fC fO) = true → S.G1 φ
  | .cmp x op y, h => by
    simp only [Pred.raw, Data.g1, Data.g1cmp, F.ecl_raw, beq_iff_eq, map_eq_iff F.inj_k,
      Option.isNone_map, Bool.or_eq_true, Bool.and_eq_true, eqNe_raw, raw_eq_null,
      Option.isNone_iff_eq_none] at h
    exact h
  | .inn x ys, h => by
    simp only [Pred.raw, Data.g1, Bool.and_eq_true, F.ecl_raw, Option.isNone_map,
      Option.isNone_iff_eq_none] at h
    refine ⟨h.1, fun y hy => ?_⟩
    have := List.all_eq_true.1 h.2 _ (List.mem_map.2 ⟨y, hy, rfl⟩)
    simpa [F.ecl_raw] using this
  | .not p, h => by simp only [Pred.raw, Data.g1] at h; exact F.g1_of p h
  | .and p q, h => by
    simp only [Pred.raw, Data.g1, Bool.and_eq_true] at h
    exact ⟨F.g1_of p h.1, F.g1_of q h.2⟩
  | .or p q, h => by
    simp only [Pred.raw, Data.g1, Bool.and_eq_true] at h
    exact ⟨F.g1_of p h.1, F.g1_of q h.2⟩
  | .all _ p, h => by simp only [Pred.raw, Data.g1] at h; exact F.g1_of p h
  | .any _ p, h => by simp only [Pred.raw, Data.g1] at h; exact F.g1_of p h
  | .count _ p _ _, h => by simp only [Pred.raw, Data.g1] at h; exact F.g1_of p h
  | .tt, _ => trivial
  | .ff, _ => trivial

theorem g6t_of (ps : List (Param E)) (t : Term E C O)
    (h : Data.g6t (ps.map (paramRaw fE)) (t.raw fE fC fO) = true) : Sys.g6t ps t := by
  cases t with
  | own o r =>
    cases r with
    | param p =>
      intro q hq hn
      simp only [Term.raw, Ref.raw, Data.g6t, getElem_raw, hq, Option.map_some,
        Option.all_some, bne_iff_ne, ne_eq, paramRaw, hn, roleRaw, not_true_eq_false] at h
    | next => trivial
    | bound => trivial
  | _ => trivial

theorem g6_of (ps : List (Param E)) :
    ∀ φ : Pred E C O, Data.g6 (ps.map (paramRaw fE)) (φ.raw fE fC fO) = true → Sys.G6 ps φ
  | .cmp x _ y, h => by
    simp only [Pred.raw, Data.g6, Bool.and_eq_true] at h
    exact ⟨g6t_of ps x h.1, g6t_of ps y h.2⟩
  | .inn x ys, h => by
    simp only [Pred.raw, Data.g6, Bool.and_eq_true] at h
    exact ⟨g6t_of ps x h.1, fun y hy =>
      g6t_of ps y (List.all_eq_true.1 h.2 _ (List.mem_map.2 ⟨y, hy, rfl⟩))⟩
  | .not p, h => by simp only [Pred.raw, Data.g6] at h; exact g6_of ps p h
  | .and p q, h => by
    simp only [Pred.raw, Data.g6, Bool.and_eq_true] at h
    exact ⟨g6_of ps p h.1, g6_of ps q h.2⟩
  | .or p q, h => by
    simp only [Pred.raw, Data.g6, Bool.and_eq_true] at h
    exact ⟨g6_of ps p h.1, g6_of ps q h.2⟩
  | .all _ p, h => by simp only [Pred.raw, Data.g6] at h; exact g6_of ps p h
  | .any _ p, h => by simp only [Pred.raw, Data.g6] at h; exact g6_of ps p h
  | .count _ p _ _, h => by simp only [Pred.raw, Data.g6] at h; exact g6_of ps p h
  | .tt, _ => trivial
  | .ff, _ => trivial

theorem g2_of (F : Fits d S fK fE fC fO fA) (ps : List (Param E)) (x : Eff C O)
    (h : d.g2 (ps.map (paramRaw fE)) (x.raw fC fO) = true) : S.G2 ps x := by
  cases x with
  | setOwn o p q =>
    simp only [Eff.raw, Data.g2, getElem_raw] at h
    cases hq : ps[q]? with
    | none => rw [hq] at h; cases h
    | some q' =>
      rw [hq] at h
      simp only [Option.map_some, paramRaw, F.clsOf_eq, F.pcls_eq, F.movesOf_eq, beq_iff_eq,
        Bool.or_eq_true, Bool.and_eq_true, Bool.not_eq_true'] at h
      refine ⟨q', hq, ?_⟩
      rcases h with h | h
      · exact Or.inl (F.inj_k _ _ h)
      · exact Or.inr h
  | setOwnLit o p v =>
    simp only [Eff.raw, Data.g2, F.pcls_eq, F.movesOf_eq, Bool.or_eq_true, Bool.not_eq_true',
      Option.isNone_iff_eq_none] at h
    exact h
  | copyCol c p q =>
    simp only [Eff.raw, Data.g2, getElem_raw] at h
    cases hq : ps[q]? with
    | none => rw [hq] at h; cases h
    | some q' =>
      rw [hq] at h
      simp only [Option.map_some, paramRaw, F.clsOf_eq, F.movesOf_eq, Bool.not_eq_true'] at h
      exact ⟨q', hq, h⟩
  | chooseOwn o p vs =>
    simp only [Eff.raw, Data.g2, F.pcls_eq, F.movesOf_eq, ← F.n, Bool.or_eq_true,
      Bool.not_eq_true', List.all_eq_true, List.mem_range, List.contains_iff_mem] at h
    exact h
  | _ => trivial

theorem g3_of (F : Fits d S fK fE fC fO fA) (h : d.checkG3 = true) : S.G3 := by
  intro o
  rcases Nat.lt_or_ge (fO o) d.ostart.length with hl | hl
  · have := List.all_eq_true.1 h (fO o) (List.mem_range.2 hl)
    simp only [Data.g3, ← F.ostart, ← F.child, F.clsOf_eq, F.pcls_eq, F.movesOf_eq, ← F.pre,
      ← F.opt, ← F.obase, Bool.and_eq_true, Bool.or_eq_true, bne_iff_ne, ne_eq, beq_iff_eq,
      Bool.not_eq_true'] at this
    obtain ⟨h1, h2⟩ := this
    refine ⟨fun hi => ?_, fun hb hp => ?_⟩
    · rw [hi] at h1
      rcases h1 with (h1 | h1) | h1
      · exact absurd rfl h1
      · exact Or.inl (F.inj_k _ _ h1)
      · exact Or.inr h1
    · rw [hb] at h2
      rcases h2 with ((h2 | h2) | h2) | h2
      · exact absurd rfl h2
      · rw [hp] at h2; cases h2
      · exact Or.inl h2
      · exact Or.inr h2
  · have hs : (S.ostart o).raw = Start.any.raw := by
      rw [F.ostart, Data.ostartOf, List.getD_eq_getElem?_getD, List.getElem?_eq_none_iff.2 hl]
      rfl
    rw [start_raw] at hs
    refine ⟨fun hi => ?_, fun hb _ => ?_⟩
    · rw [hs] at hi; cases hi
    · rw [hs] at hb; cases hb

theorem g4_of (F : Fits d S fK fE fC fO fA)
    (hp : d.params.all (fun ps => ps.all fun q => q.1 < d.cls.length) = true)
    (h : d.checkG4 = true) (a : A) : S.G4 a := by
  intro p hc o ho
  have hm : (Eff.create p).raw fC fO ∈ d.effsOf (fA a) :=
    F.effs a ▸ List.mem_map.2 ⟨_, hc, rfl⟩
  have h4 := List.all_eq_true.1 (List.all_eq_true.1 h (fA a)
    (List.mem_range.2 (lt_of_mem_getD hm))) _ hm
  simp only [Eff.raw] at h4
  have hpe : Data.pent (d.paramsOf (fA a)) p = some (d.childOf (fO o)) := by
    rw [← F.params a, pent_raw, ho, Option.map_some, F.child]
  rcases Nat.lt_or_ge (fO o) d.child.length with hl | hl
  · have := List.all_eq_true.1 h4 (fO o) (List.mem_range.2 hl)
    simp only [hpe, bne_self_eq_false, Bool.false_or, ← F.opt, ← F.obase, F.pcls_eq,
      F.movesOf_eq, Bool.or_eq_true, Bool.and_eq_true, beq_iff_eq, Bool.not_eq_true',
      List.any_eq_true, ← F.effs a, List.mem_map] at this
    rcases this with (h1 | h1) | ⟨_, ⟨y, hy, rfl⟩, hw⟩
    · exact Or.inl h1
    · exact Or.inr (Or.inl h1)
    · cases y <;> simp only [Eff.raw, Data.writesOwn, Bool.and_eq_true, beq_iff_eq,
        Bool.false_eq_true] at hw
      · obtain ⟨ho', rfl⟩ := hw
        rw [F.inj_o _ _ ho'] at hy
        exact Or.inr (Or.inr (Or.inl ⟨_, hy⟩))
      · obtain ⟨ho', rfl⟩ := hw
        rw [F.inj_o _ _ ho'] at hy
        exact Or.inr (Or.inr (Or.inr ⟨_, hy⟩))
  · exfalso
    have hc : d.childOf (fO o) = d.cls.length := by
      rw [Data.childOf, List.getD_eq_getElem?_getD, List.getElem?_eq_none_iff.2 hl]
      rfl
    rw [hc, Data.pent, Option.map_eq_some_iff] at hpe
    obtain ⟨q, hq, hq1⟩ := hpe
    obtain ⟨r, hr, hqr⟩ := getD_mem (List.mem_of_getElem? hq)
    have := List.all_eq_true.1 (List.all_eq_true.1 hp r hr) q hqr
    rw [hq1] at this
    simp at this

theorem hyp_of (F : Fits d S fK fE fC fO fA)
    (hp : d.params.all (fun ps => ps.all fun q => q.1 < d.cls.length) = true)
    (h1 : d.checkG1 = true) (h2 : d.checkG2 = true) (h3 : d.checkG3 = true)
    (h4 : d.checkG4 = true) (h6 : d.checkG6 = true) : S.Hyp where
  g1 a φ hφ := by
    have hm : φ.raw fE fC fO ∈ d.guardsOf (fA a) := F.guards a ▸ List.mem_map.2 ⟨φ, hφ, rfl⟩
    exact F.g1_of φ (List.all_eq_true.1 (List.all_eq_true.1 h1 (fA a)
      (List.mem_range.2 (lt_of_mem_getD hm))) _ hm)
  g2 a x hx := by
    have hm : x.raw fC fO ∈ d.effsOf (fA a) := F.effs a ▸ List.mem_map.2 ⟨x, hx, rfl⟩
    have := List.all_eq_true.1 (List.all_eq_true.1 h2 (fA a)
      (List.mem_range.2 (lt_of_mem_getD hm))) _ hm
    rw [← F.params a] at this
    exact F.g2_of _ x this
  g3 := F.g3_of h3
  g4 := F.g4_of hp h4
  g6 a φ hφ := by
    have hm : φ.raw fE fC fO ∈ d.guardsOf (fA a) := F.guards a ▸ List.mem_map.2 ⟨φ, hφ, rfl⟩
    have := List.all_eq_true.1 (List.all_eq_true.1 h6 (fA a)
      (List.mem_range.2 (lt_of_mem_getD hm))) _ hm
    rw [← F.params a] at this
    exact g6_of _ φ this

/-- **The check is sound**: a system that fits a certificate `check` accepts meets `WF`,
`Built` and `Hyp`. -/
theorem check_sound (F : Fits d S fK fE fC fO fA) (h : d.check = true) :
    S.WF ∧ S.Built ∧ S.Hyp := by
  simp only [Data.check, Bool.and_eq_true] at h
  obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨⟨hw, -⟩, hg⟩, he⟩, hn⟩, hm⟩, h1⟩, h2⟩, h3⟩, h4⟩, h6⟩ := h
  simp only [Data.wellFormed, Bool.and_eq_true] at hw
  exact ⟨F.wf_of hg he, F.built_of hn hm, F.hyp_of hw.2 h1 h2 h3 h4 h6⟩

/-- So `local_` holds of the system's action model: the read and write sets computed from
the syntax bound what its guards and effects look at (Theorem A8's `Local`). -/
theorem local_of_check [DecidableEq E] [DecidableEq C] [DecidableEq O] {LE : List E}
    {LC : List C} {LO : List O} {LA : List A} {hE : ∀ e, e ∈ LE} {hC : ∀ c, c ∈ LC}
    {hO : ∀ o, o ∈ LO} {hA : ∀ a, a ∈ LA} (F : Fits d S fK fE fC fO fA) (h : d.check = true) :
    Act.Local (S.model LE LC LO LA hE hC hO hA) :=
  Sys.local_ (F.check_sound h).2.1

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
  | .not p => .not (cookPred p)
  | .and p q => .and (cookPred p) (cookPred q)
  | .or p q => .or (cookPred p) (cookPred q)
  | .all e p => .all e (cookPred p)
  | .any e p => .any e (cookPred p)
  | .count e p op m => .count e (cookPred p) (cookOp op) m

def cookEff : REff → Eff Nat Nat
  | .create p => .create p
  | .delete p => .delete p
  | .setCol c p v => .setCol c p v
  | .copyCol c p q => .copyCol c p q
  | .setOwn o p q => .setOwn o p q
  | .setOwnLit o p v => .setOwnLit o p v
  | .chooseCol c p vs => .chooseCol c p vs
  | .chooseOwn o p vs => .chooseOwn o p vs
  | .trans c p arms => .trans c p arms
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

/-- The system a certificate names, over numbers. `creset`, `cany` and `cdom`, which no
hypothesis reads, are set to every column reset, base start, no values. -/
def sysOf (d : Data) : Sys Nat Nat Nat Nat Nat where
  n := d.nOf
  moves := d.movesOf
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
  | .not p => by simp only [cookPred, Pred.raw, raw_cookPred p]
  | .and p q => by simp only [cookPred, Pred.raw, raw_cookPred p, raw_cookPred q]
  | .or p q => by simp only [cookPred, Pred.raw, raw_cookPred p, raw_cookPred q]
  | .all e p => by simp only [cookPred, Pred.raw, raw_cookPred p]; rfl
  | .any e p => by simp only [cookPred, Pred.raw, raw_cookPred p]; rfl
  | .count e p op m => by simp only [cookPred, Pred.raw, raw_cookPred p, raw_cookOp]; rfl

theorem raw_cookEff (x : REff) : (cookEff x).raw id id = x := by cases x <;> rfl

theorem raw_cookStart (x : RStart) : (cookStart x).raw = x := by cases x <;> rfl

theorem raw_cookRole (r : RRole) : roleRaw (cookRole r) = r := by cases r <;> rfl

/-- **`Fits` is not vacuous**: a certificate's own system fits it. -/
theorem fits_sysOf (d : Data) : Fits d (sysOf d) id id id id id where
  inj_k _ _ h := h
  inj_e _ _ h := h
  inj_c _ _ h := h
  inj_o _ _ h := h
  n _ := rfl
  moves _ := rfl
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
