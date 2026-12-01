import RdraIsh.Deep.LocalSBuilt
import RdraIsh.Deep.Local3Model
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The model's states with their run marks set apart

docs/design/lean-deep-compile.md, "Split use cases". The run marks of a state are read by the
split use case's steps alone: an ordinary step neither reads nor writes them but for a created
row's, which start empty. A state without its run marks (`eraseS`) steps as the model without
the split (`MS`) does, and the encoding reads it alike (`enc1_erase`).
-/

namespace RdraIsh.Deep

/-! ## Erasing the run marks -/

def eraseRow (r : Row) : Row := { r with runs := [] }

def eraseS (s : State) : State := s.map (·.map eraseRow)

theorem rows_erase (s : State) (e : Nat) : (eraseS s).rows e = (s.rows e).map eraseRow := by
  simp only [State.rows, eraseS, List.getD_eq_getElem?_getD, List.getElem?_map]
  cases s[e]? <;> rfl

theorem row_erase (s : State) (e k : Nat) : (eraseS s).row e k = eraseRow (s.row e k) := by
  simp only [State.row, rows_erase, List.getD_eq_getElem?_getD, List.getElem?_map]
  cases (s.rows e)[k]? <;> rfl

theorem length_rows_erase (s : State) (e : Nat) : ((eraseS s).rows e).length = (s.rows e).length := by
  rw [rows_erase, List.length_map]

theorem put_erase (s : State) (e k : Nat) (r : Row) :
    eraseS (s.put e k r) = (eraseS s).put e k (eraseRow r) := by
  simp only [eraseS, State.put, State.rows, List.map_set, List.getD_eq_getElem?_getD,
    List.getElem?_map]
  congr 1
  cases s[e]? <;> simp [List.map_set]

theorem slots_erase (a : Act) (s : State) : a.slots (eraseS s) = a.slots s := by
  simp only [Act.slots, rows_erase, List.length_map]
  split
  · simp only [List.findIdx?_map, Function.comp_def]
    rfl
  · congr 1
    funext i
    simp only [List.getD_eq_getElem?_getD, List.getElem?_map]
    cases (s.rows a.ent)[i]? <;> rfl

theorem presentSlots_erase (s : State) (p : Nat) : (eraseS s).presentSlots p = s.presentSlots p := by
  simp only [State.presentSlots, length_rows_erase, row_erase]
  rfl

theorem ownerChoices_erase (a : Act) (e : Ent) (s : State) :
    a.ownerChoices e (eraseS s) = a.ownerChoices e s := by
  simp only [Act.ownerChoices, presentSlots_erase]

theorem deleteOk_erase (M : Model) (s : State) (p i : Nat) :
    M.deleteOk (eraseS s) p i = M.deleteOk s p i := by
  simp only [Model.deleteOk, rows_erase, List.all_map, Function.comp_def]
  rfl

theorem enc_erase {M : Model} {T : TS} (s : State) : enc M T (eraseS s) = enc M T s := by
  simp only [enc, row_erase]
  rfl

theorem enc1_erase {M : Model} {T : TS} (s : State) : enc1 M T (eraseS s) = enc1 M T s := by
  simp only [enc1, enc_erase]
  congr 1
  funext v col
  simp only [ownerCols, ownerAt, row_erase]
  rfl

/-! ## A step's rows without their run marks -/

theorem writeOpts_erase (kind : Kind) (ws : List Write) (m : Nat) (e : Ent) (r start : Row)
    (pv : Row → Nat → Nat → Option Val) :
    writeOpts kind ws m e (eraseRow r) start pv = writeOpts kind ws m e r start pv := rfl

theorem startRow_erase_pick (kind : Kind) (hk : kind ≠ .delete) (e : Ent) (os : List (Option Nat))
    (r : Row) (p : List (Nat × Val × Option Guard)) :
    pickRow (startRow kind e os (eraseRow r)) p = eraseRow (pickRow (startRow kind e os r) p) := by
  cases kind with
  | delete => exact absurd rfl hk
  | _ => rfl

/-- A row's successors without its run marks are its successors without theirs. -/
theorem post_erase {a : Act} {m : Nat} {e : Ent} {pv : Row → Nat → Nat → Option Val}
    {os : List (Option Nat)} (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) (r n : Row) :
    n ∈ a.post m e rowHolds pv os (eraseRow r) ↔
      ∃ n' ∈ a.post m e rowHolds pv os r, n = eraseRow n' := by
  by_cases hk : a.kind = .delete
  · unfold Act.post
    rw [hk]
    have hrh : rowHolds (eraseRow r) a.guard = rowHolds r a.guard :=
      rowHolds_vals (x := eraseRow r) (y := r) rfl _
    simp only [hrh]
    by_cases hg : rowHolds r a.guard = true <;> simp [hg, eraseRow]
  · have hf : ∀ p, rowHolds (readRow a.kind (pickRow (startRow a.kind e os (eraseRow r)) p)
        (eraseRow r)) = rowHolds (readRow a.kind (pickRow (startRow a.kind e os r) p) r) := by
      intro p
      funext g
      apply rowHolds_vals
      simp only [readRow, startRow_erase_pick _ hk]
      split <;> rfl
    rw [mem_post_nc hk hcp, writeOpts_erase]
    simp only [mem_post_nc hk hcp, hf]
    constructor
    · rintro ⟨p, hp, hg, hpg, rfl⟩
      refine ⟨pickRow (startRow a.kind e os r) p, ⟨p, ?_, hg, hpg, rfl⟩,
        startRow_erase_pick _ hk e os r p⟩
      rw [writeOpts_read hcp]; exact hp
    · rintro ⟨_, ⟨p, hp, hg, hpg, rfl⟩, rfl⟩
      refine ⟨p, ?_, hg, hpg, (startRow_erase_pick _ hk e os r p).symm⟩
      rw [writeOpts_read hcp]; exact hp

/-- A row's successor keeps its run marks, but a created row's, which start empty. -/
theorem post_runs {a : Act} {m : Nat} {e : Ent} {pv : Row → Nat → Nat → Option Val}
    {os : List (Option Nat)} (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) {r n : Row}
    (hn : n ∈ a.post m e rowHolds pv os r) :
    n.runs = if a.kind = .create then [] else r.runs := by
  by_cases hk : a.kind = .delete
  · unfold Act.post at hn
    rw [hk] at hn
    simp only at hn
    split at hn
    · simp only [List.mem_singleton] at hn
      subst hn
      simp [hk]
    · simp at hn
  · obtain ⟨p, -, -, -, rfl⟩ := (mem_post_nc hk hcp n).mp hn
    cases hka : a.kind with
    | delete => exact absurd hka hk
    | create => simp [pickRow, startRow, hka]
    | update => simp [pickRow, startRow, hka]

end RdraIsh.Deep
