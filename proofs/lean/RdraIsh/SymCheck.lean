import RdraIsh.SyntaxCheck

/-!
# What C17's part of the syntax check means

`SyntaxCert.lean`'s `checkGroup` adds three things to a certificate's check, and this file
says what each one gives:

- `Fits.check_inv`: a check outside guards (an invariant, a premise, an `after` assertion,
  a property's or a `can_reach`'s predicate) that `checkChecksWf` and `checkChecksG1` accept
  has the same value at `(g(s), g(t))` and `g` of its rows as at `(s, t)`, for every
  `g ∈ G_s`, wherever every row it reads is not absent. That is (G6) outside guards in the
  form the proof of Theorem A18 reads it: the evaluators read these predicates only where
  their rows are present or deleted, which is read from the code (`expr.rs`, `lasso.rs`,
  `reach.rs`) and tested by `g6.rs`. A single-state check is read with `t = s`.
- `act_tie`: a sample `checkAct` accepts, `Group::apply`'s image of a state under a
  permutation, is `Sys.act` of that state on the certificate's own system `sysOf d`, read
  through the layout (`decode`): every model permutation `g` that agrees with the sample's
  on the classes' slots maps the decoded state to the decoded image.
- `layoutOk` says the layout reads every byte of the state once, so the decoded state is the
  whole state but the clock, which `actOk` holds to stay.
-/

namespace RdraIsh.SymAct

open SCert
open Act (Role Param)

variable {K E C O A : Type}

/-! ## Checks outside guards -/

/-- A check's rows as `Existing` parameters. -/
def checkParams (ps : List E) : List (Param E) := ps.map fun e => ⟨e, .existing⟩

theorem checkParams_raw (fE : E → Nat) (ps : List E) :
    (checkParams ps).map (paramRaw fE) = Data.checkPs (ps.map fE) := by
  simp [checkParams, Data.checkPs, paramRaw, roleRaw]

theorem checkParams_get {ps : List E} {p : Nat} {q : Param E}
    (h : (checkParams ps)[p]? = some q) : ps[p]? = some q.entity := by
  simp only [checkParams, List.getElem?_map] at h
  cases hp : ps[p]? with
  | none => rw [hp] at h; simp at h
  | some e => rw [hp] at h; simp only [Option.map_some, Option.some.injEq] at h; rw [← h]

/-- **(G6) outside guards, on the certificate's checks**: a check `checkGroup` accepts keeps
its value under every `g ∈ G_s`, at any two states in which every row it reads is not
absent. -/
theorem Fits.check_inv [DecidableEq E] [DecidableEq C] [DecidableEq O] {d : Data}
    {S : Sys K E C O A} {fK : K → Nat} {fE : E → Nat} {fC : C → Nat} {fO : O → Nat}
    {fA : A → Nat} (F : Fits d S fK fE fC fO fA) (hw : d.checkChecksWf = true)
    (h1 : d.checkChecksG1 = true) (ps : List E) (φ : Pred E C O)
    (hm : (ps.map fE, φ.raw fE fC fO) ∈ d.checks) (g : Perm S.n) (s t : St E C O)
    (b : Nat → Nat) (hg : S.mem s g) (hs : ∀ p e, ps[p]? = some e → s.ex e (b p) ≠ .absent)
    (ht : ∀ p e, ps[p]? = some e → t.ex e (b p) ≠ .absent) :
    S.eval (S.act g s) (S.act g t) (S.mvSlot g (checkParams ps) b) [] φ = S.eval s t b [] φ := by
  have hwφ := List.all_eq_true.1 hw _ hm
  have h1φ := List.all_eq_true.1 h1 _ hm
  simp only [Bool.and_eq_true] at hwφ
  rw [← checkParams_raw] at hwφ
  have hpwf : S.pwf (checkParams ps) [] φ := F.pwf_of (checkParams ps) [] φ hwφ.1
  have h6 : Sys.G6 (checkParams ps) φ := g6_of (checkParams ps) φ hwφ.2
  have hG1 : S.G1 φ := F.g1_of φ h1φ
  exact Sys.eval_mv g s t b hg (checkParams ps)
    (fun p q hq _ => hs p q.entity (checkParams_get hq))
    (fun p q hq => ht p q.entity (checkParams_get hq)) φ [] [] hpwf hG1 h6 rfl
    (fun i e h => by simp at h)

/-! ## `Group::apply` against `act` -/

/-- An existence byte (`Value::ABSENT`, `PRESENT`, `DELETED`). -/
def exOfB (v : Nat) : Ex := if v == 0 then .absent else if v == 1 then .present else .deleted

/-- An owner byte: an optional owner holds `null` as 0 and slot `k` as `k + 1`. -/
def ownOfB (opt : Bool) (v : Nat) : Option Nat :=
  if opt then (if v == 0 then none else some (v - 1)) else some v

/-- A state's bytes as a state of `sysOf d`, through the layout. Past the last entity, column
or owner, and past a class's slots, a row is absent, holds 0 and names no row; the clock is
not read. -/
def decode (d : Data) (s : Array Nat) : St Nat Nat Nat where
  ex e j := if e < d.cls.length ∧ j < d.nOf (d.clsOf e) then exOfB (s.getD (d.exoffOf e + j) 0)
    else .absent
  col c j := if c < d.cent.length ∧ j < d.nOf (d.clsOf (d.centOf c)) then
      s.getD (d.coffOf c + j) 0 else 0
  own o j := if o < d.child.length ∧ j < d.nOf (d.clsOf (d.childOf o)) then
      ownOfB (d.optOf o) (s.getD (d.ooffOf o + j) 0) else none
  now := 0

section Tie

variable {d : Data} {perm : Array Nat} {g : Perm (sysOf d).n}

theorem fR_total (hgp : ∀ κ k, k < d.nOf κ → g.f κ k = d.fR perm κ k) (κ k : Nat) :
    g.f κ k = d.fR perm κ k := by
  by_cases hk : k < d.nOf κ
  · exact hgp κ k hk
  · have := g.fix κ k (Nat.le_of_not_lt hk)
    simp only [Data.fR, hk, ite_false]
    exact this

theorem ownOfB_relB (hgp : ∀ κ k, k < d.nOf κ → g.f κ k = d.fR perm κ k) (o v : Nat) :
    ownOfB (d.optOf o) (d.relB perm o v) = (ownOfB (d.optOf o) v).map (g.f (d.pcls o)) := by
  unfold ownOfB Data.relB
  cases hopt : d.optOf o with
  | false => simp [fR_total hgp]
  | true =>
    by_cases hv : v = 0
    · simp [hv]
    · simp [hv, fR_total hgp]

/-- A slot of a class is `g` of the slot `g⁻¹` takes it to, and the two are in range
together. -/
theorem slot_of (g : Perm (sysOf d).n) (κ j : Nat) :
    ∃ k, j = g.f κ k ∧ (j < d.nOf κ ↔ k < d.nOf κ) ∧ g.finv κ j = k := by
  refine ⟨g.finv κ j, (g.right κ j).symm, ?_, rfl⟩
  constructor
  · exact g.finv_lt
  · intro hk
    have := g.f_lt hk
    rwa [g.right] at this

/-- **`Group::apply` is the model's `act`**: when every byte of the image is the one
`actOk` names, the decoded image is `act g` of the decoded state, for every `g` that agrees
with `perm` on the classes' slots. -/
theorem act_tie (s out : Array Nat) (h : d.actOk perm s out = true)
    (hch : d.child.all (· < d.cls.length) = true)
    (hgp : ∀ κ k, k < d.nOf κ → g.f κ k = d.fR perm κ k) :
    decode d out = (sysOf d).act g (decode d s) := by
  have ht := fR_total hgp
  simp only [Data.actOk, Bool.and_eq_true, List.all_eq_true, List.mem_range, beq_iff_eq] at h
  obtain ⟨⟨⟨hex, hcol⟩, hown⟩, _⟩ := h
  apply St.ext'
  · funext e j
    obtain ⟨k, rfl, hr, hk⟩ := slot_of g (d.clsOf e) j
    show _ = (decode d s).ex e (g.finv (d.clsOf e) _)
    rw [hk]
    simp only [decode]
    by_cases he : e < d.cls.length
    · by_cases hkn : k < d.nOf (d.clsOf e)
      · rw [ite_eq_left ⟨he, hr.2 hkn⟩, ite_eq_left ⟨he, hkn⟩, ht, hex e he k hkn]
      · rw [ite_eq_right (fun h => hkn (hr.1 h.2)), ite_eq_right (fun h => hkn h.2)]
    · rw [ite_eq_right (fun h => he h.1), ite_eq_right (fun h => he h.1)]
  · funext c j
    obtain ⟨k, rfl, hr, hk⟩ := slot_of g (d.clsOf (d.centOf c)) j
    show _ = (decode d s).col c (g.finv (d.clsOf (d.centOf c)) _)
    rw [hk]
    simp only [decode]
    by_cases hc : c < d.cent.length
    · by_cases hkn : k < d.nOf (d.clsOf (d.centOf c))
      · rw [ite_eq_left ⟨hc, hr.2 hkn⟩, ite_eq_left ⟨hc, hkn⟩, ht, hcol c hc k hkn]
      · rw [ite_eq_right (fun h => hkn (hr.1 h.2)), ite_eq_right (fun h => hkn h.2)]
    · rw [ite_eq_right (fun h => hc h.1), ite_eq_right (fun h => hc h.1)]
  · funext o j
    obtain ⟨k, rfl, hr, hk⟩ := slot_of g (d.clsOf (d.childOf o)) j
    show _ = (if (decode d s).ex (d.childOf o) (g.finv (d.clsOf (d.childOf o)) _) = .absent
      then (decode d s).own o (g.finv (d.clsOf (d.childOf o)) _)
      else Sys.rel (sysOf d) g o ((decode d s).own o (g.finv (d.clsOf (d.childOf o)) _)))
    rw [hk]
    simp only [decode]
    by_cases ho : o < d.child.length
    · by_cases hkn : k < d.nOf (d.clsOf (d.childOf o))
      · have hce : d.childOf o < d.cls.length := by
          have := List.all_eq_true.1 hch (d.childOf o) (by
            simp only [Data.childOf, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem ho,
              Option.getD_some]
            exact List.getElem_mem ho)
          simpa using this
        have hlt := hr.2 hkn
        simp only [ho, hkn, hlt, hce, and_self, ↓reduceIte]
        rw [ht, hown o ho k hkn]
        by_cases hab : s.getD (d.exoffOf (d.childOf o) + k) 0 = 0
        · simp [hab, exOfB]
        · have hne : exOfB (s.getD (d.exoffOf (d.childOf o) + k) 0) ≠ .absent := by
            simp only [exOfB, beq_iff_eq, hab, ite_false]
            split <;> simp
          simp only [hab, hne, ↓reduceIte, ownOfB_relB hgp]
          rfl
      · have hlt : ¬ g.f (d.clsOf (d.childOf o)) k < d.nOf (d.clsOf (d.childOf o)) :=
          fun h => hkn (hr.1 h)
        simp [hkn, hlt]
    · simp [ho, Sys.rel]
  · rfl

end Tie

end RdraIsh.SymAct
