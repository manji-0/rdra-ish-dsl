import RdraIsh.Deep.LocalSModel
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The soundness of the local check of split use cases

docs/design/lean-deep-compile.md, "Split use cases". A model state is encoded as the encoding of
the model without the split (`MS`) in the built system without the run var (`TS0`), with the
run var's column appended: the run marks of the first step's entity (`encS`). An ordinary step
moves the first part alone; the first step of the split marks its row, and the second clears the
mark of the row it binds as earlier.
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-- Not a param an earlier step binds. -/
def notEarlier (p : Param) : Bool := match p.role with | .earlier _ => false | _ => true

/-- What `checkS` gives, unpacked. -/
structure SCtx (M : Model) (T : TS) (β : Bounds) where
  sp : Split
  a1 : Act
  a2 : Act
  rv : Nat
  bA : Nat
  b1 : Action
  b2 : Action
  x : Var
  p0 : Param
  hspl : M.splits = [sp]
  hsteps : sp.steps = [a1, a2]
  hAB : a1.ent ≠ a2.ent
  hkeys : ∀ e ∈ M.ents, e.keys = []
  hnames : ((MS M).acts.map (·.name)).Nodup' = true
  hrun : RunVar T rv
  hx : T.var? rv = some x
  hxk : x.kind = .run bA sp.name
  hxb : x.base = 0
  hxs : x.start = .base
  hxd : ∃ d0 d1, x.dom = .enum [d0, d1]
  hbA : bent M T a1.ent = some bA
  hb1 : T.acts.find? (·.name == a1.name) = some b1
  hb2 : T.acts.find? (·.name == a2.name) = some b2
  hr1 : runOk rv 0 (if a1.kind = .create then none else some 0) 1 b1 = true
  hp1 : b1.params.all notEarlier = true
  hr2 : runOk rv 1 (some 1) 0 b2 = true
  hp2 : b2.params = [p0, ⟨bA, .earlier 1⟩]
  hp0 : notEarlier p0 = true
  he2 : (b2.effects.all fun x => x.var? == some rv || (effBinds x).all (· == 0)) = true
  hg2 : (b2.guards.all fun g => g.reads rv || g.params.all (· == 0)) = true
  hother : (T.acts.all fun b => b.name == a1.name || b.name == a2.name ||
    (b.guards.all (!·.reads rv) && b.effects.all (·.var? != some rv) &&
      b.params.all notEarlier)) = true
  hc1 : check1 (MS M) (TS0 T rv) β = true

theorem SCtx.of (h : checkS M T β = true) : Nonempty (SCtx M T β) := by
  unfold checkS at h
  split at h
  · rename_i sp rv hspl hrv
    split at h
    · rename_i a1 a2 hsteps
      simp only [Bool.and_eq_true] at h
      obtain ⟨⟨⟨⟨⟨⟨⟨hAB, hkeys⟩, hnames⟩, hlast⟩, hvar⟩, hacts⟩, hother⟩, hc1⟩ := h
      simp only [bne_iff_ne, ne_eq] at hAB
      simp only [List.all_eq_true, List.isEmpty_iff] at hkeys
      simp only [beq_iff_eq] at hlast
      split at hvar
      · rename_i x bA hx hbA
        simp only [Bool.and_eq_true, beq_iff_eq, List.all_eq_true, bne_iff_ne, ne_eq,
          Bool.not_eq_true', List.contains_iff_mem] at hvar
        obtain ⟨⟨⟨⟨hxk, hxb⟩, hxs⟩, hxd⟩, hents⟩ := hvar
        split at hacts
        · rename_i b1 b2 hb1 hb2
          simp only [Bool.and_eq_true] at hacts
          obtain ⟨⟨⟨⟨⟨hr1, hp1⟩, hr2⟩, hp2⟩, he2⟩, hg2⟩ := hacts
          split at hp2
          · rename_i p0 p1 hps
            simp only [Bool.and_eq_true, beq_iff_eq, Option.some.injEq] at hp2
            obtain ⟨⟨hp0, hp1r⟩, hp1e⟩ := hp2
            have hp1' : p1 = ⟨bA, .earlier 1⟩ := by
              cases p1; simp_all
            subst hp1'
            refine ⟨⟨sp, a1, a2, rv, bA, b1, b2, x, p0, hspl, hsteps, hAB, hkeys, hnames,
              ⟨by omega, fun e en hen => ?_⟩, hx, hxk, hxb, hxs, ?_, hbA, hb1, hb2, hr1, ?_,
              hr2, hps, hp0, ?_, ?_, ?_, hc1⟩⟩
            · have := hents en (List.mem_of_getElem? hen)
              refine ⟨this.1, fun hc => ?_⟩
              have h2 := this.2
              simp [hc] at h2
            · split at hxd
              · exact ⟨_, _, by assumption⟩
              · cases hxd
            · exact hp1
            · exact he2
            · exact hg2
            · exact hother
          · simp at hp2
        · simp at hacts
      · simp at hvar
    · simp at h
  · simp at h

/-! ## The built actions -/

/-- An ordinary built action steps as itself in the built system without the run var, the run
column kept. -/
theorem step_other (c : SCtx M T β) {b : Action} (hb : b ∈ T.acts) (h1 : b.name ≠ c.a1.name)
    (h2 : b.name ≠ c.a2.name) {S0 : Built.State} (hl : S0.length = c.rv) (R : List Nat)
    (t : Built.State) :
    t ∈ stepOf T b (S0 ++ [R]) ↔ ∃ t0 ∈ stepOf (TS0 T c.rv) b S0, t = t0 ++ [R] := by
  have ho := (List.all_eq_true.mp c.hother) b hb
  simp only [Bool.or_eq_true, beq_iff_eq, h1, h2, false_or, Bool.and_eq_true,
    List.all_eq_true, Bool.not_eq_true'] at ho
  obtain ⟨⟨hg, he⟩, -⟩ := ho
  have hA : RunAssigns c.rv b.effects := by
    intro x hx hxv
    have := he x hx
    simp [hxv] at this
  have hfe : b.effects.filter (·.var? != some c.rv) = b.effects :=
    List.filter_eq_self.mpr fun x hx => he x hx
  have hR : ∀ bd, runsAfter c.rv bd b.effects R = R := by
    intro bd
    rw [runsAfter_filter, List.filter_eq_nil_iff.mpr fun x hx hxv => by
      have := he x hx; simp_all]
    rfl
  simp only [stepOf, List.mem_flatMap, bindings_app c.hrun hl]
  constructor
  · rintro ⟨bd, hbd, ht⟩
    obtain ⟨hte, htg⟩ := List.mem_filter.mp ht
    rw [effects_app c.hrun hl R hA, hfe, hR] at hte
    obtain ⟨t0, ht0, rfl⟩ := List.mem_map.mp hte
    have htl : t0.length = c.rv := (length_effects ht0).trans hl
    refine ⟨t0, ⟨bd, hbd, List.mem_filter.mpr ⟨ht0, ?_⟩⟩, rfl⟩
    rw [← htg]
    apply all_congr_mem'
    intro g hgm
    exact (eval_app c.hrun hl htl R R (hg g hgm)).symm
  · rintro ⟨t0, ⟨bd, hbd, ht0⟩, rfl⟩
    obtain ⟨ht0e, ht0g⟩ := List.mem_filter.mp ht0
    have htl : t0.length = c.rv := (length_effects ht0e).trans hl
    refine ⟨bd, hbd, List.mem_filter.mpr ⟨?_, ?_⟩⟩
    · rw [effects_app c.hrun hl R hA, hfe, hR]
      exact List.mem_map_of_mem ht0e
    · rw [← ht0g]
      apply all_congr_mem'
      intro g hgm
      exact eval_app c.hrun hl htl R R (hg g hgm)

theorem effects_guards (T : TS) (a : Action) (G : List Pred) :
    T.effects { a with guards := G } = T.effects a := rfl

/-- The run guards of a step's built action: none for a create of the first step, else one
`run(param p) == x`, which reads the run column. -/
theorem runGuards_eval (c : SCtx M T β) {S0 t : Built.State} (hl : S0.length = c.rv)
    (R : List Nat) {P : List Nat} {p y : Nat} {x : Option Nat} {b : Action}
    (h : runOk c.rv p x y b = true) :
    ((b.guards.filter (·.reads c.rv)).all fun g => T.eval (S0 ++ [R]) t P [] g) =
      match x with
      | some x => (R.getD (P.getD p 0) 0 == x)
      | none => true := by
  simp only [runOk, Bool.and_eq_true] at h
  obtain ⟨⟨hg, -⟩, -⟩ := h
  cases x with
  | none =>
    simp only [List.isEmpty_iff] at hg
    rw [hg]; rfl
  | some x =>
    simp only [Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at hg
    obtain ⟨hlen, hall⟩ := hg
    obtain ⟨g0, hg0⟩ := List.length_eq_one_iff.mp hlen
    rw [hg0]
    simp only [List.all_cons, List.all_nil, Bool.and_true]
    exact eval_runGuard hl R c.hx c.hxd (hall g0 (by rw [hg0]; exact List.mem_singleton_self _))

theorem effects_ext {T : TS} {a a' : Action} (hp : a.params = a'.params)
    (he : a.effects = a'.effects) : T.effects a = T.effects a' := by
  cases a; cases a'
  simp only at hp he
  subst hp he
  rfl

theorem stripRun_params1 (c : SCtx M T β) : (stripRun c.rv c.b1).params = c.b1.params :=
  List.filter_eq_self.mpr fun p hp => (List.all_eq_true.mp c.hp1) p hp

/-- The first step's built action under one binding: where the row carries no run mark (but for
a create), it steps as itself without the run var, and marks the row. -/
theorem step1_bind (c : SCtx M T β) {S0 : Built.State} (hl : S0.length = c.rv) (R : List Nat)
    (k : Nat) (t : Built.State) :
    t ∈ (T.effects c.b1 [k] (S0 ++ [R])).filter
        (fun t => c.b1.guards.all fun g => T.eval (S0 ++ [R]) t [k] [] g) ↔
      (c.a1.kind = .create ∨ R.getD k 0 = 0) ∧
      ∃ t0 ∈ ((TS0 T c.rv).effects (stripRun c.rv c.b1) [k] S0).filter
          (fun t0 => (stripRun c.rv c.b1).guards.all fun g => (TS0 T c.rv).eval S0 t0 [k] [] g),
        t = t0 ++ [R.set k 1] := by
  have hA := runAssigns_of_runOk c.hr1
  have hra := runsAfter_one c.hr1 [k] R
  simp only [List.getD_cons_zero] at hra
  have hstrip : (TS0 T c.rv).effects { c.b1 with
      effects := (c.b1.effects.filter (·.var? != some c.rv)) } [k] S0 =
      (TS0 T c.rv).effects (stripRun c.rv c.b1) [k] S0 := by
    rw [effects_ext (T := TS0 T c.rv)
      (a := { c.b1 with effects := (c.b1.effects.filter (·.var? != some c.rv)) })
      (a' := stripRun c.rv c.b1) (stripRun_params1 c).symm rfl]
  have hrg : ∀ t, ((c.b1.guards.filter (·.reads c.rv)).all fun g =>
      T.eval (S0 ++ [R]) t [k] [] g) = (c.a1.kind == .create || R.getD k 0 == 0) := by
    intro t
    by_cases hcr : c.a1.kind = .create
    · have h1 : runOk c.rv 0 none 1 c.b1 = true := by simpa [hcr] using c.hr1
      rw [runGuards_eval c hl R h1]
      simp [hcr]
    · have h1 : runOk c.rv 0 (some 0) 1 c.b1 = true := by simpa [hcr] using c.hr1
      rw [runGuards_eval c hl R h1]
      simp [hcr]
  rw [List.mem_filter, effects_app c.hrun hl R hA, hra, hstrip, List.mem_map,
    all_partition (·.reads c.rv), hrg]
  constructor
  · rintro ⟨⟨t0, ht0, rfl⟩, hg⟩
    have htl : t0.length = c.rv := (length_effects ht0).trans hl
    simp only [Bool.and_eq_true] at hg
    obtain ⟨hr, hg⟩ := hg
    refine ⟨?_, t0, List.mem_filter.mpr ⟨ht0, ?_⟩, rfl⟩
    · simpa using hr
    · rw [← hg]
      simp only [stripRun]
      apply all_congr_mem'
      intro g hgm
      exact (eval_app c.hrun hl htl R _ (by simpa using (List.mem_filter.mp hgm).2)).symm
  · rintro ⟨hr, t0, ht0, rfl⟩
    obtain ⟨ht0e, ht0g⟩ := List.mem_filter.mp ht0
    have htl : t0.length = c.rv := (length_effects ht0e).trans hl
    refine ⟨⟨t0, ht0e, rfl⟩, ?_⟩
    simp only [Bool.and_eq_true]
    refine ⟨?_, ?_⟩
    · simpa using hr
    · rw [← ht0g]
      simp only [stripRun]
      apply all_congr_mem'
      intro g hgm
      exact eval_app c.hrun hl htl R _ (by simpa using (List.mem_filter.mp hgm).2)

end RdraIsh.Deep
