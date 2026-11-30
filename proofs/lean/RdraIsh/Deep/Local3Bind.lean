import RdraIsh.Deep.Local3Step
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# One binding of an action of `Core₂ₐ`

docs/design/lean-deep-compile.md, "Core₃". `Core₂ₐ`'s step of one action (`succ_enc2`) at one
binding (`bind_step2`): the binding's successors whose guards hold are the encodings of the
model's successors at its slot and owners, where the reads of other rows and the quantifiers
hold. The two parts of a two-entity step take their bindings from the whole's, so `Core₃ₐ`
needs the step at a binding rather than over all of them.
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-- One binding of an action of `Core₂ₐ`. -/
theorem bind_step2 (hc : Base1 (M2 M) T β) (h2 : Core2a M) {s : State}
    (hI : Inv1 M T β.intMax s) {a : Act} (ha : a ∈ M.acts) {b : Action}
    (hab : actOk2 M T β.intMax a b = true) {e : Ent} (he : M.ents[a.ent]? = some e)
    {k : Nat} (hk : k ∈ a.slots s) {ps : List Nat}
    (hc1 : a.kind = .create → ps ∈ parentChoices e s) (hc2 : a.kind ≠ .create → ps = [])
    (t : Built.State) :
    t ∈ (T.effects b (k :: ps) (enc1 M T s)).filter
        (fun t => b.guards.all fun g => T.eval (enc1 M T s) t (k :: ps) [] g) ↔
      parentCond M s a k (ownersOf a e ps) = true ∧
        (a.kind = .delete → M.deleteOk s a.ent k = true) ∧
        ∃ r ∈ (paramAct a).post β.intMax e rowHolds (fun _ _ _ => none) (ownersOf a e ps)
            (s.row a.ent k),
          t = enc1 M T (s.put a.ent k r) := by
  have hab1 := actOk1_of_actOk2 hab
  have hpa : paramAct a ∈ (M2 M).acts := List.mem_map.mpr ⟨a, ha, rfl⟩
  have hab' := hab
  unfold actOk2 at hab'
  obtain ⟨bi, hbi⟩ : ∃ bi, bent M T a.ent = some bi := by
    cases h : bent M T a.ent with
    | none => simp [he, h] at hab'
    | some bi => exact ⟨bi, rfl⟩
  obtain ⟨en, hen⟩ := ent_of_bent hbi
  simp only [he, hbi, Bool.and_eq_true] at hab'
  obtain ⟨⟨⟨⟨⟨⟨-, hpo⟩, hco⟩, hfo⟩, hcp⟩, hqo⟩, -⟩ := hab'
  -- The guards: the step's own, then the reads of other rows and the quantifiers.
  have hguards : ∀ t', (b.guards.all fun g => T.eval (enc1 M T s) t' (k :: ps) [] g) =
      ((dropPR b).guards.all (fun g => T.eval (enc1 M T s) t' (k :: ps) [] g) &&
        parentCond M s a k (ownersOf a e ps)) := by
    intro t'
    rw [all_partition isOtherRead, all_split _ _ _ _ (b.guards.filter fun g => !isOtherRead g),
      other_guards hc h2 hI ha he hbi hen hpo hco hfo hcp (slots_lt hk) hc1 t',
      quant_guards hc hI hqo t' (k :: ps) rfl (nowOf a s k (ownersOf a e ps))]
    simp only [parentCond, dropPR]
    cases ((List.map Built.Pred.split1 (b.guards.filter fun g => !isOtherRead g)).all
      fun g => T.eval (enc1 M T s) t' (k :: ps) [] g) <;> simp [Bool.and_comm]
  have hps : a.kind = .create → ps.length = (e.keys.filter (!·.optional)).length :=
    fun h => (cartesian_length (hc1 h)).trans (by simp)
  have hstep := bind_step1 (M := M2 M) hc hI hpa hab1 he hbi hen (k := k) hk ps hps hc2 t
  rw [List.filter_congr (q := fun t' => (dropPR b).guards.all
      (fun g => T.eval (enc1 M T s) t' (k :: ps) [] g) && parentCond M s a k (ownersOf a e ps))
      fun t' _ => hguards t', mem_filter_andQ]
  exact and_congr_right fun _ => hstep

end RdraIsh.Deep
