import RdraIsh.Deep.LocalSBuilt
import RdraIsh.Deep.Local3Sound
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The steps of a split use case of any number of steps

docs/design/lean-deep-compile.md, "Split use cases". Step `n` of a split use case whose steps
write distinct entities moves its own row as an action of its kind moves it, and marks the row
of each earlier step's entity it binds (`mem_splitN`, `markRows`).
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

/-! ## Guards on the step's row -/

theorem post_rowHolds (M : Model) (s : State) {a : Act} {m : Nat} {e : Ent} {k : Nat}
    {os : List (Option Nat)} {r : Row}
    (hg : ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [])
    (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) :
    a.post m e (M.guardHolds s a.ent k none) (M.parentVal s a.ent) os r =
      a.post m e rowHolds (fun _ _ _ => none) os r := by
  rw [post_congr (h2 := rowHolds) fun x g hg' => guardHolds_row M s a.ent k x (hg g hg'),
    post_parent_congr (OwnCopies.of_none hcp)]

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
theorem succActs_MS {M : Model} {m : Nat} {s t : State} {j : Nat} (hp : M.pathFree = true)
    (hj : j < M.acts.length) :
    (∃ l, (l, t) ∈ M.succActs m s ∧ l.act = j) ↔ ∃ l, (l, t) ∈ (MS M).succ m s ∧ l.act = j := by
  rw [mem_succActs_at, mem_succ_at (M := MS M) (by rfl) hp j, MS_acts_lt hj, branch_MS]

theorem eraseDups_of_nodup' : ∀ (l : List Nat), l.Nodup' = true → l.eraseDups = l
  | [], _ => rfl
  | a :: as, h => by
    simp only [List.Nodup', Bool.and_eq_true, Bool.not_eq_true', List.contains_eq_mem,
      decide_eq_false_iff_not] at h
    rw [List.eraseDups_cons]
    have hf : as.filter (fun b => !b == a) = as :=
      List.filter_eq_self.mpr fun b hb => by
        simp only [Bool.not_eq_true', beq_eq_false_iff_ne]
        exact fun he => h.1 (he ▸ hb)
    rw [hf, eraseDups_of_nodup' as h.2]

theorem nodup'_take : ∀ (l : List Nat) (n : Nat), l.Nodup' = true → (l.take n).Nodup' = true
  | [], _, _ => by simp [List.Nodup']
  | _ :: _, 0, _ => rfl
  | a :: as, n + 1, h => by
    simp only [List.Nodup', Bool.and_eq_true, Bool.not_eq_true', List.contains_eq_mem,
      decide_eq_false_iff_not] at h
    simp only [List.take_succ_cons, List.Nodup', Bool.and_eq_true, Bool.not_eq_true',
      List.contains_eq_mem, decide_eq_false_iff_not]
    exact ⟨fun hm => h.1 (List.mem_of_mem_take hm), nodup'_take as n h.2⟩

/-- A pick of one candidate per entity, as pairs. -/
theorem mem_cartesian_pairs {L : Nat → List Nat} :
    ∀ (xs : List Nat) (bound : List (Nat × Nat)),
      bound ∈ cartesian (xs.map fun x => (L x).map (x, ·)) ↔
        ∃ js : List Nat, js.length = xs.length ∧ (∀ p ∈ xs.zip js, p.2 ∈ L p.1) ∧
          bound = xs.zip js
  | [], bound => by simp [cartesian]
  | x :: xs, bound => by
    simp only [List.map_cons, cartesian, List.mem_flatMap, List.mem_map]
    constructor
    · rintro ⟨_, ⟨j, hj, rfl⟩, rest, hrest, rfl⟩
      obtain ⟨js, hl, hall, rfl⟩ := (mem_cartesian_pairs xs rest).mp hrest
      refine ⟨j :: js, by simp [hl], ?_, rfl⟩
      intro p hp
      simp only [List.zip_cons_cons, List.mem_cons] at hp
      rcases hp with rfl | hp
      · exact hj
      · exact hall p hp
    · rintro ⟨js, hl, hall, rfl⟩
      cases js with
      | nil => simp at hl
      | cons j js =>
        simp only [List.zip_cons_cons]
        refine ⟨(x, j), ⟨j, hall (x, j) (by simp), rfl⟩, xs.zip js,
          (mem_cartesian_pairs xs _).mpr ⟨js, by simpa using hl, fun p hp => hall p (by simp [hp]),
            rfl⟩, rfl⟩

/-- Every row a step binds as earlier takes mark `v`. -/
def markRows (v : Nat) (bound : List (Nat × Nat)) (t : State) : State :=
  bound.foldl (fun t (x, j) => t.put x j ((t.row x j).setRun 0 v)) t

/-- Step `n` of a split use case whose steps write distinct entities: its row moves as an action
of its kind moves it, where it carries no run mark but for a create, and for each earlier
step's entity a row whose mark is `n` is bound; every row bound takes the next mark. The
step's row moves as `F` says, which `hpost` reads its guards into. -/
theorem mem_splitN {M : Model} {m : Nat} {s t : State} {sp : Split} {n : Nat} {a : Act}
    (hnd : (sp.steps.map (·.ent)).Nodup' = true) {F : Ent → Nat → List (Option Nat) → List Row}
    (hpost : ∀ e i os, a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) os
      (s.row a.ent i) = F e i os) :
    (∃ l, (l, t) ∈ M.splitSucc m s 0 n sp a) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ i ∈ a.slots s,
        (a.kind = .create ∨ (s.row a.ent i).run 0 = 0) ∧
        (a.kind = .delete → M.deleteOk s a.ent i = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ F e i os,
        ∃ js : List Nat, js.length = ((sp.steps.take n).map (·.ent)).length ∧
          (∀ p ∈ ((sp.steps.take n).map (·.ent)).zip js,
            p.2 < (s.rows p.1).length ∧ (s.row p.1 p.2).run 0 = n) ∧
          t = markRows (nextMark n sp.steps.length) (((sp.steps.take n).map (·.ent)).zip js)
            (s.put a.ent i (r.setRun 0 (nextMark n sp.steps.length))) := by
  have hed : ((sp.steps.take n).map (·.ent)).eraseDups = (sp.steps.take n).map (·.ent) := by
    apply eraseDups_of_nodup'
    rw [List.map_take]
    exact nodup'_take _ n hnd
  have hnext : (if n + 1 < sp.steps.length then n + 1 else 0) = nextMark n sp.steps.length := rfl
  unfold Model.splitSucc
  simp only [hed, hnext]
  split
  · rename_i he
    simp [he]
  · rename_i e he
    simp only [List.mem_flatMap, List.mem_filter, hpost]
    constructor
    · rintro ⟨l, i, ⟨hi, hr0⟩, hm⟩
      split at hm
      · simp at hm
      · rename_i hd
        simp only [List.mem_flatMap, List.mem_map] at hm
        obtain ⟨os, hos, r, hr, bound, hb, heq⟩ := hm
        obtain ⟨js, hl, hall, rfl⟩ := (mem_cartesian_pairs _ bound).mp hb
        refine ⟨e, he, i, hi, ?_, ?_, os, hos, r, hr, js, hl, fun p hp => ?_, ?_⟩
        · simpa using hr0
        · intro hk; simpa [hk] using hd
        · have := hall p hp
          simp only [List.mem_filter, List.mem_range, beq_iff_eq] at this
          exact this
        · simp only [Prod.mk.injEq] at heq
          rw [← heq.2]
          rfl
    · rintro ⟨e', he', i, hi, hr0, hd, os, hos, r, hr, js, hl, hall, rfl⟩
      rw [he] at he'
      cases he'
      refine ⟨{ act := 0, slot := i, slot2 := some (1000 + n) }, i, ⟨hi, by simpa using hr0⟩, ?_⟩
      rw [if_neg (by cases hk : a.kind <;> simp_all)]
      simp only [List.mem_flatMap, List.mem_map]
      refine ⟨os, hos, r, hr, _, (mem_cartesian_pairs _ _).mpr ⟨js, hl, fun p hp => ?_, rfl⟩, rfl⟩
      have := hall p hp
      simp only [List.mem_filter, List.mem_range, beq_iff_eq]
      exact this

end RdraIsh.Deep
