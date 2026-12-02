import RdraIsh.Deep.Props

/-!
# A deep embedding of the language: a guard protects an `after` assertion

`after(UC).assert(ψ)` reads an entity the step does not bind on the row a guard of `UC` joins
to the step's row along its `.along(…)` path, existentially, in the state after the step
(D17, `Model.afterHolds`); the guard reads the same path the same way, in the state before
(D6). So a guard that compares what the assertion compares protects it, unless the step
changes what the path reads. `check --guards` reports such a guard as protecting the
assertion. Two theorems say so:

- `chain_frame`: a path read (`State.chain`) that holds before a step holds after it when the
  step keeps what the read reads: every present row of a hop's entity stays present, keeps
  the atoms of its hop, and keeps the keys the path follows from it (`Keeps`), and the row the
  path starts at keeps the key of the first hop (`StartKept`). This is the statement for any
  step: "the step writes neither the columns the atoms read nor a key on the path".
- `guard_protects_after`: for a step of a use case that updates one entity, whose path leaves
  that entity at its first hop, the hypotheses of `chain_frame` hold by D8 alone (an update
  keeps its row's keys, and no other row changes), so the guard's reading of its path on the
  state before the step gives the assertion's reading on the state after it.

`readHolds_parent` ties the path read of one hop to the guard read of the parent (`At.parent`).
A guard's own `.along` path is read by `State.nodesHold` (`Model.paths`, `Deep/Paths.lean`).
-/

namespace RdraIsh.Deep

/-- The keys a path read of `hops` follows from the row a hop reaches: the hop's own key when
it is `down`, and the key of the next hop when that is `up`. -/
def Hop.readKeys (h : Hop) (next : Option Hop) : List Nat :=
  (match h with
   | .down _ k => [k]
   | .up _ _ => []) ++
  (match next with
   | some (.up k _) => [k]
   | _ => [])

/-- Step `s → t` keeps what a path read of `hops` reads (`State.chain`): each row of each hop's
entity present in `s` is present in `t`, meets the hop's atoms in `t` when it does in `s`, and
keeps its owner on every key the path follows from it (`Hop.readKeys`). -/
def Keeps (s t : State) : List (Hop × Expr) → Prop
  | [] => True
  | (h, φ) :: rest =>
    (∀ j, (s.row h.ent j).ex = .present →
      (t.row h.ent j).ex = .present ∧
      (φ.eval (s.row h.ent j) = true → φ.eval (t.row h.ent j) = true) ∧
      ∀ k ∈ h.readKeys (rest.head?.map Prod.fst),
        (t.row h.ent j).owners.getD k none = (s.row h.ent j).owners.getD k none) ∧
    Keeps s t rest

/-- The row a path read starts at keeps the key of the path's first hop, when that is `up`. -/
def StartKept (r r' : Row) (hops : List (Hop × Expr)) : Prop :=
  ∀ k e, hops.head?.map Prod.fst = some (.up k e) → r'.owners.getD k none = r.owners.getD k none

/-- A present row is a row of the state: past the rows of its entity, `State.row` is absent. -/
theorem State.lt_of_present {t : State} {e j : Nat} (h : (t.row e j).ex = .present) :
    j < (t.rows e).length := by
  rcases Nat.lt_or_ge j (t.rows e).length with hj | hj
  · exact hj
  · have : t.row e j = { ex := .absent, vals := [] } := by
      unfold State.row
      simp [List.getD_eq_getElem?_getD, List.getElem?_eq_none hj]
    rw [this] at h
    cases h

/-- **A frame for path reads.** A path read that holds in `s` from row `r` at slot `i` holds in
`t` from `r'` at the same slot, when the step keeps what it reads (`Keeps`, `StartKept`). -/
theorem chain_frame {s t : State} :
    ∀ (hops : List (Hop × Expr)) (i : Nat) (r r' : Row),
      s.chain (i, r) hops = true → StartKept r r' hops → Keeps s t hops →
      t.chain (i, r') hops = true
  | [], _, _, _, _, _, _ => by simp [State.chain]
  | (h, φ) :: rest, i, r, r', hs, hstart, hkeep => by
    obtain ⟨hrow, hrest⟩ := hkeep
    cases h with
    | up k e =>
      simp only [Hop.ent] at hrow
      have hk : r'.owners.getD k none = r.owners.getD k none := hstart k e rfl
      simp only [List.getD_eq_getElem?_getD] at hk
      simp only [State.chain, List.getD_eq_getElem?_getD] at hs ⊢
      rw [hk]
      cases hj : r.owners[k]?.getD none with
      | none => simp [hj] at hs
      | some j =>
        simp only [hj, Bool.and_eq_true, beq_iff_eq] at hs ⊢
        obtain ⟨⟨hp, hφ⟩, hc⟩ := hs
        obtain ⟨hp', hφ', hkeys⟩ := hrow j hp
        refine ⟨⟨hp', hφ' hφ⟩, chain_frame rest j _ _ hc ?_ hrest⟩
        intro k' e' hnext
        apply hkeys k'
        simp [Hop.readKeys, hnext]
    | down e k =>
      simp only [Hop.ent] at hrow
      simp only [State.chain, List.any_eq_true, List.mem_range, Bool.and_eq_true,
        beq_iff_eq] at hs ⊢
      obtain ⟨j, -, ⟨⟨⟨hp, ho⟩, hφ⟩, hc⟩⟩ := hs
      obtain ⟨hp', hφ', hkeys⟩ := hrow j hp
      refine ⟨j, State.lt_of_present hp', ⟨⟨⟨hp', ?_⟩, hφ' hφ⟩, ?_⟩⟩
      · rw [hkeys k (by simp [Hop.readKeys])]
        exact ho
      · refine chain_frame rest j _ _ hc ?_ hrest
        intro k' e' hnext
        apply hkeys k'
        simp [Hop.readKeys, hnext]

/-- A step keeps every path read whose rows it leaves as they were. -/
theorem keeps_of_rows {s t : State} :
    ∀ (hops : List (Hop × Expr)), (∀ x ∈ hops, ∀ j, t.row x.1.ent j = s.row x.1.ent j) →
      Keeps s t hops
  | [], _ => trivial
  | (h, φ) :: rest, hsame => by
    refine ⟨fun j hp => ?_, keeps_of_rows rest fun x hx => hsame x (List.mem_cons_of_mem _ hx)⟩
    have hj := hsame (h, φ) (List.mem_cons_self ..) j
    simp only at hj
    rw [hj]
    exact ⟨hp, id, fun _ _ => rfl⟩

/-- Replacing a slot's row leaves the slot's row either the new row or, when the slot is past
the state, as it was. -/
theorem State.row_put_self (s : State) (e i : Nat) (r : Row) :
    (s.put e i r).row e i = r ∨ (s.put e i r).row e i = s.row e i := by
  by_cases he : e < s.length
  · by_cases hi : i < (s.rows e).length
    · exact Or.inl (State.row_put_same s e i r he hi)
    · right
      unfold State.put State.row State.rows at *
      simp only [List.getD_eq_getElem?_getD] at *
      rw [List.getElem?_set_self he]
      simp [Nat.le_of_not_lt hi]
  · right
    unfold State.put State.row State.rows
    simp [List.getD_eq_getElem?_getD, Nat.le_of_not_lt he]

/-- Every label of a two-entity step names its action's index. -/
theorem succ2_act {M : Model} {m : Nat} {s t : State} {a : Act} {k : Nat} {o : Other}
    {l : Label} (h : (l, t) ∈ M.succ2 m s a k o) : l.act = k := by
  unfold Model.succ2 Model.succ2R at h
  split at h
  · simp only [List.mem_flatMap, List.mem_ite_nil_left, List.mem_map] at h
    obtain ⟨_, _, _, _, _, _, _, _, _, _, _, heq⟩ := h
    cases heq
    rfl
  · simp at h

/-- A step of a use case `M.acts[l.act]` that writes one entity replaces the row of the slot its
label names by a successor row of D8. -/
theorem succActs_one {M : Model} {m : Nat} {s t : State} {l : Label} {a : Act}
    (h : (l, t) ∈ M.succActs m s) (ha : M.acts[l.act]? = some a) (hone : a.other = none) :
    ∃ (e : Ent) (os : List (Option Nat)) (r : Row),
      M.ents[a.ent]? = some e ∧
      r ∈ a.post m e (M.guardHolds s a.ent l.slot none) (M.parentVal s a.ent) os
        (s.row a.ent l.slot) ∧
      t = s.put a.ent l.slot r := by
  unfold Model.succActs at h
  simp only [List.mem_flatMap] at h
  obtain ⟨⟨a', k⟩, hak, hin⟩ := h
  have hk : M.acts[k]? = some a' := List.mem_zipIdx_iff_getElem?.mp hak
  cases ho : a'.other with
  | some o =>
    simp only [ho] at hin
    have := succ2_act hin
    subst this
    rw [hk] at ha
    cases ha
    simp [hone] at ho
  | none =>
    simp only [ho] at hin
    split at hin
    · simp at hin
    · rename_i e he
      simp only [List.mem_flatMap] at hin
      obtain ⟨i, _, hin⟩ := hin
      split at hin
      · simp at hin
      · simp only [List.mem_flatMap, List.mem_map] at hin
        obtain ⟨os, _, r, hr, heq⟩ := hin
        cases heq
        rw [hk] at ha
        cases ha
        exact ⟨e, os, r, he, hr, rfl⟩

/-- **A guard protects an `after` assertion.** A step of a use case that updates one entity
(`M.acts[l.act]`, one row, `updates`), and a path read `hops` from the step's row whose rows
are all of other entities: if the guard's existential reading of the path holds on the state
before the step, from the row it updates, then the assertion that reads the same path from the
same row holds after it (`Model.afterHolds`, D17). The step writes only its own row's columns,
and an update keeps the row's keys (D8), so it writes neither a column the path's atoms read
nor a key on the path. -/
theorem guard_protects_after {M : Model} {m : Nat} {s t : State} {l : Label} {a : Act}
    (hstep : (l, t) ∈ M.succActs m s) (ha : M.acts[l.act]? = some a) (hone : a.other = none)
    (hkind : a.kind = .update) {hops : List (Hop × Expr)} (hent : ∀ x ∈ hops, x.1.ent ≠ a.ent)
    (hguard : s.chain (l.slot, s.row a.ent l.slot) hops = true) (name : String) :
    M.afterHolds s t l a { name, anchor := .act l.act, reads := [.along .param hops] } =
      true := by
  obtain ⟨e, os, r, -, hr, rfl⟩ := succActs_one hstep ha hone
  have hown : r.owners = (s.row a.ent l.slot).owners := ((Act.post_shape hr).2.1 hkind).2
  have hchain : (s.put a.ent l.slot r).chain (l.slot, (s.put a.ent l.slot r).row a.ent l.slot)
      hops = true := by
    refine chain_frame hops l.slot _ _ hguard ?_ ?_
    · intro k _ _
      rcases State.row_put_self s a.ent l.slot r with h | h <;> rw [h]
      rw [hown]
    · refine keeps_of_rows hops fun x hx j => ?_
      exact State.row_put_other s a.ent l.slot x.1.ent j r (Or.inl (hent x hx))
  simp [Model.afterHolds, Model.boundRow, hchain]

/-- The guard read of the parent a row names on its key `k` (`At.parent`), without quantifiers,
is the path read of one `up` hop to the parent. -/
theorem readHolds_parent {M : Model} {s : State} {ent slot k : Nat} {now : Row} {φ : Expr}
    {key : Key} (hkey : M.ents[ent]?.bind (·.keys[k]?) = some key) :
    M.readHolds s ent slot now none { place := .parent k, body := φ } =
      s.chain (slot, now) [(.up k key.parent, φ)] := by
  simp only [Model.readHolds, hkey, State.chain]
  cases now.owners.getD k none <;> simp
end RdraIsh.Deep
