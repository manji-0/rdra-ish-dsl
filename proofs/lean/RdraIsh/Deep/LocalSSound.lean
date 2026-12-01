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

end RdraIsh.Deep
