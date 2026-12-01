import RdraIsh.Deep.LocalSkBuilt
import RdraIsh.Deep.LocalSModel
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The steps of a split use case of any number of steps

docs/design/lean-deep-compile.md, "Split use cases". Step `n` of a split use case whose steps
write distinct entities moves its own row as an action of its kind moves it, and marks the row
of each earlier step's entity it binds (`mem_splitN`, `markRows`).
-/

namespace RdraIsh.Deep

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
step's entity a row whose mark is `n` is bound; every row bound takes the next mark. -/
theorem mem_splitN {M : Model} {m : Nat} {s t : State} {sp : Split} {n : Nat} {a : Act}
    (hnd : (sp.steps.map (·.ent)).Nodup' = true)
    (hg : ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = [])
    (hcp : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) :
    (∃ l, (l, t) ∈ M.splitSucc m s 0 n sp a) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ i ∈ a.slots s,
        (a.kind = .create ∨ (s.row a.ent i).run 0 = 0) ∧
        (a.kind = .delete → M.deleteOk s a.ent i = true) ∧ ∃ os ∈ a.ownerChoices e s,
        ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) os (s.row a.ent i),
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
    simp only [List.mem_flatMap, List.mem_filter, post_rowHolds M s hg hcp]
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
