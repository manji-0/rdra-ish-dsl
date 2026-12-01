import RdraIsh.Deep.LocalSBuilt
import RdraIsh.Deep.Local3Sound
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

/-! ## The split use case's steps -/

theorem post_rowHolds (M : Model) (s : State) {a : Act} {m : Nat} {e : Ent} {k : Nat}
    {os : List (Option Nat)} {r : Row}
    (hg : ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [])
    (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) :
    a.post m e (M.guardHolds s a.ent k none) (M.parentVal s a.ent) os r =
      a.post m e rowHolds (fun _ _ _ => none) os r := by
  rw [post_congr (h2 := rowHolds) fun x g hg' => guardHolds_row M s a.ent k x (hg g hg'),
    post_parent_congr hcp]

/-- The first step of a split use case of two steps: its row moves as an action of its kind
moves it, where it carries no run mark but for a create, and takes the mark. -/
theorem mem_split0 {M : Model} {m : Nat} {s t : State} {sp : Split} {a1 a2 : Act}
    (hsp : sp.steps = [a1, a2])
    (hg : ∀ g ∈ Act.guards a1, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [])
    (hcp : ∀ w ∈ a1.writes, ∀ c ∈ w.choices, c.copy = none) :
    (∃ l, (l, t) ∈ M.splitSucc m s 0 0 sp a1) ↔
      ∃ e, M.ents[a1.ent]? = some e ∧ ∃ i ∈ a1.slots s,
        (a1.kind = .create ∨ (s.row a1.ent i).run 0 = 0) ∧
        (a1.kind = .delete → M.deleteOk s a1.ent i = true) ∧ ∃ os ∈ a1.ownerChoices e s,
        ∃ r ∈ a1.post m e rowHolds (fun _ _ _ => none) os (s.row a1.ent i),
          t = s.put a1.ent i (r.setRun 0 1) := by
  unfold Model.splitSucc
  simp (config := { decide := true }) only [hsp, List.length_cons, List.length_nil,
    Nat.zero_add, ↓reduceIte, List.take_zero, List.map_nil, List.eraseDups_nil, cartesian,
    List.map_cons, List.map_nil, List.foldl_nil]
  split
  · rename_i he
    simp [he]
  · rename_i e he
    simp only [List.mem_flatMap, List.mem_filter, List.mem_map, List.mem_singleton,
      post_rowHolds M s hg hcp]
    constructor
    · rintro ⟨l, i, ⟨hi, hr0⟩, hm⟩
      split at hm
      · simp at hm
      · rename_i hd
        simp only [List.mem_flatMap, List.mem_map, List.mem_singleton] at hm
        obtain ⟨os, hos, r, hr, -, ⟨_, rfl, rfl⟩, -⟩ := hm
        refine ⟨e, he, i, hi, ?_, ?_, os, hos, r, hr, rfl⟩
        · simpa using hr0
        · intro hk; simpa [hk] using hd
    · rintro ⟨e', he', i, hi, hr0, hd, os, hos, r, hr, rfl⟩
      rw [he] at he'
      cases he'
      refine ⟨{ act := 0, slot := i, slot2 := some (1000 + 0) }, i, ⟨hi, by simpa using hr0⟩, ?_⟩
      rw [if_neg (by cases hk : a1.kind <;> simp_all)]
      simp only [List.mem_flatMap, List.mem_singleton]
      exact ⟨os, hos, r, hr, rfl⟩

/-- The second step of a split use case of two steps: its row moves as an action of its kind
moves it, where it carries no run mark but for a create; and a row of the first step's entity
that carries the mark of the first step loses it. -/
theorem mem_split1 {M : Model} {m : Nat} {s t : State} {sp : Split} {a1 a2 : Act}
    (hsp : sp.steps = [a1, a2])
    (hg : ∀ g ∈ Act.guards a2, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [])
    (hcp : ∀ w ∈ a2.writes, ∀ c ∈ w.choices, c.copy = none) :
    (∃ l, (l, t) ∈ M.splitSucc m s 0 1 sp a2) ↔
      ∃ e, M.ents[a2.ent]? = some e ∧ ∃ i ∈ a2.slots s,
        (a2.kind = .create ∨ (s.row a2.ent i).run 0 = 0) ∧
        (a2.kind = .delete → M.deleteOk s a2.ent i = true) ∧ ∃ os ∈ a2.ownerChoices e s,
        ∃ r ∈ a2.post m e rowHolds (fun _ _ _ => none) os (s.row a2.ent i),
        ∃ j < (s.rows a1.ent).length, (s.row a1.ent j).run 0 = 1 ∧
          t = (s.put a2.ent i (r.setRun 0 0)).put a1.ent j
            (((s.put a2.ent i (r.setRun 0 0)).row a1.ent j).setRun 0 0) := by
  unfold Model.splitSucc
  simp (config := { decide := true }) only [hsp, List.length_cons, List.length_nil,
    ↓reduceIte, List.take_succ_cons, List.take_zero, List.map_cons, List.map_nil,
    List.eraseDups_cons, List.eraseDups_nil, List.filter_nil, cartesian]
  split
  · rename_i he
    simp [he]
  · rename_i e he
    simp only [List.mem_flatMap, List.mem_filter, List.mem_map, List.mem_singleton,
      post_rowHolds M s hg hcp]
    constructor
    · rintro ⟨l, i, ⟨hi, hr0⟩, hm⟩
      split at hm
      · simp at hm
      · rename_i hd
        simp only [List.mem_flatMap, List.mem_map, List.mem_singleton, List.mem_filter,
          List.mem_range] at hm
        obtain ⟨os, hos, r, hr, _, ⟨_, ⟨j, ⟨hj, hj1⟩, rfl⟩, rfl⟩, heq⟩ := hm
        refine ⟨e, he, i, hi, ?_, ?_, os, hos, r, hr, j, hj, ?_, ?_⟩
        · simpa using hr0
        · intro hk; simpa [hk] using hd
        · simpa using hj1
        · simp only [Prod.mk.injEq] at heq
          rw [← heq.2]
          simp
    · rintro ⟨e', he', i, hi, hr0, hd, os, hos, r, hr, j, hj, hj1, rfl⟩
      rw [he] at he'
      cases he'
      refine ⟨{ act := 0, slot := i, slot2 := some (1000 + 1) }, i, ⟨hi, by simpa using hr0⟩, ?_⟩
      rw [if_neg (by cases hk : a2.kind <;> simp_all)]
      simp only [List.mem_flatMap, List.mem_map, List.mem_singleton, List.mem_filter,
        List.mem_range]
      exact ⟨os, hos, r, hr, _, ⟨_, ⟨j, ⟨hj, by simpa using hj1⟩, rfl⟩, rfl⟩, by simp⟩

/-! ## The ordinary actions -/

/-- The successors of the use cases labelled with action `j` are those of action `j`. -/
theorem mem_succActs_at {M : Model} {m : Nat} {s t : State} (j : Nat) :
    (∃ l, (l, t) ∈ M.succActs m s ∧ l.act = j) ↔
      ∃ a, M.acts[j]? = some a ∧ ∃ l, (l, t) ∈ M.branch m s a j := by
  rw [succActs_branch]
  simp only [List.mem_flatMap, Prod.exists, List.mem_zipIdx_iff_getElem?]
  constructor
  · rintro ⟨l, ⟨a, k, hk, hl⟩, rfl⟩
    have := branch_act hl
    subst this
    exact ⟨a, hk, l, hl⟩
  · rintro ⟨a, hj, l, hl⟩
    exact ⟨l, ⟨a, j, hj, hl⟩, branch_act hl⟩

theorem branch_MS {M : Model} : (MS M).branch = M.branch := rfl

theorem MS_acts_lt {M : Model} {j : Nat} (hj : j < M.acts.length) :
    (MS M).acts[j]? = M.acts[j]? := by
  simp [MS, List.getElem?_append_left hj]

/-- An ordinary action's successors are those of the model without the split. -/
theorem succActs_MS {M : Model} {m : Nat} {s t : State} {j : Nat} (hj : j < M.acts.length) :
    (∃ l, (l, t) ∈ M.succActs m s ∧ l.act = j) ↔ ∃ l, (l, t) ∈ (MS M).succ m s ∧ l.act = j := by
  rw [mem_succActs_at, mem_succ_at (M := MS M) (by rfl) j, MS_acts_lt hj, branch_MS]

end RdraIsh.Deep
