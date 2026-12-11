import RdraIsh.GraphCheck
import RdraIsh.Deep.Semantics

/-!
# Temporal properties of the deep embedding (D19 to D22)

What a property of a model (`Model.props`, `Deep/Syntax.lean`) says of a transition system over
the deep embedding's states, and its decision on an explored graph (`GraphCheck.lean`), with
soundness.

**Bindings (semantics.md, "Temporal properties").** A binding `b` gives each binder `k`
of the property a slot, `b[k]`, of the binder's entity. `Property.rows` reads the row it
binds; `pres` asks every bound row to be present, `linked` every owner equality of the link
to hold, and the trigger `trig` is both. An operand (`PExpr`) is read by D5 on the bound rows whatever their existence. The property holds
when it holds for every binding (`Property.Holds`).

**The forms (`Property.HoldsAt`, per binding).**

* `always(x)` (D19): every reachable state where the trigger holds meets `x`.
* `stable(p)`, `unchanged(c…).when(p)` (D19): every step from a reachable state, read by
  `Property.stepOk`: from a state where the trigger and `p` hold to one where the bound rows are
  present, `p` holds after, or each column is as it was.
* `precedes(p, q)` (D19): no finite trace whose states all fail `trig ∧ p` ends in a state of
  `trig ∧ q`.
* `eventually(x)`, `leads_to(x, y)` (D21) under `WF_vars(Next)` (D20, `LTS.WFNext`):
  `LTS.LiveHolds` with the trigger `trig` (and `x`, for `leads_to`) and the goal `x` (or `y`),
  conjoined with `pres` under `.present()` (`Property.liveTrig`, `Property.liveGoal`). These are
  the predicates `p` and `q` of `Refines.check_leadsTo`. `.fair(…)` is not modelled: the verdict
  is the one under `WF_vars(Next)` alone, as `refines` decides `H`'s.
* `can_reach(g)` (D22): from every reachable state where the trigger holds, a path within
  `pres` reaches a state of `g`.

The forms are stated over any `LTS State α`, so the same definitions serve `Model.lts` and the
use-case-named system of the refinement check.

**The decision.** `Property.decide G` decides each form on the graph `G`, per binding of
`Property.bindings G`: every slot below the most rows any state of `G` has of the binder's
entity. A binding past them binds a row that is absent in every state of the graph, so its
trigger never holds and the form holds of it (`holdsAt_of_noTrig`). `decide_sound`: on a graph
`G` that is the system's (`Graph.ok`), `decide = true` gives `Property.Holds`.
-/

namespace RdraIsh.Deep

open RdraIsh.Graph

/-- The rows a binding binds: binder `k`'s, of its entity at slot `b[k]`. -/
def Property.rows (P : Property) (s : State) (b : List Nat) (k : Nat) : Row :=
  s.row (P.binders.getD k 0) (b.getD k 0)

/-- An operand on the rows `rows` binds (D5 per row). -/
def PExpr.eval (rows : Nat → Row) : PExpr → Bool
  | .atom k x => x.eval (rows k)
  | .not e => !e.eval rows
  | .and x y => x.eval rows && y.eval rows
  | .or x y => x.eval rows || y.eval rows
  | .tt => true

/-- `pres_b`: every bound row is present (semantics.md, "Temporal properties"). -/
def Property.pres (P : Property) (s : State) (b : List Nat) : Bool :=
  (List.range P.binders.length).all fun k => (P.rows s b k).ex == .present

/-- `ℓ_b`: every owner equality of the link holds. -/
def Property.linked (P : Property) (s : State) (b : List Nat) : Bool :=
  P.links.all fun l => (P.rows s b l.child).owners.getD l.key none == some (b.getD l.parent 0)

/-- `trig_b` (semantics.md, "Temporal properties"). -/
def Property.trig (P : Property) (s : State) (b : List Nat) : Bool :=
  P.pres s b && P.linked s b

/-- An operand read under the binding. -/
def Property.ev (P : Property) (s : State) (b : List Nat) (x : PExpr) : Bool :=
  x.eval (P.rows s b)

/-- The goal `x`, with `pres_b` under `.present()` (D21). -/
def Property.goal (P : Property) (s : State) (b : List Nat) (x : PExpr) : Bool :=
  (!P.present || P.pres s b) && P.ev s b x

/-- D21's `trig_b ∧ cause_b`: the trigger, and the cause of a `leads_to`; `false` for a form that
is not a liveness form. -/
def Property.liveTrig (P : Property) (b : List Nat) (s : State) : Bool :=
  match P.kind with
  | .eventually _ => P.trig s b
  | .leadsTo x _ => P.trig s b && P.ev s b x
  | _ => false

/-- D21's `goal_b`; `true` for a form that is not a liveness form. -/
def Property.liveGoal (P : Property) (b : List Nat) (s : State) : Bool :=
  match P.kind with
  | .eventually x => P.goal s b x
  | .leadsTo _ y => P.goal s b y
  | _ => true

/-- The step `s → t` meets `stable` or `unchanged` (D19); `true` for the other forms. -/
def Property.stepOk (P : Property) (b : List Nat) (s t : State) : Bool :=
  match P.kind with
  | .stable p => !(P.trig s b && P.ev s b p && P.pres t b) || P.ev t b p
  | .unchanged cols w => !(P.trig s b && P.ev s b w && P.pres t b) ||
      cols.all fun (k, c) => (P.rows t b k).get c == (P.rows s b k).get c
  | _ => true

/-- `trig_b ∧ x_b`. -/
def Property.both (P : Property) (b : List Nat) (x : PExpr) (s : State) : Bool :=
  P.trig s b && P.ev s b x

/-- The property holds of `M` at the binding `b` (D19, D21 under `WF_vars(Next)`, D22). -/
def Property.HoldsAt {α : Type} (P : Property) (M : LTS State α) (b : List Nat) : Prop :=
  match P.kind with
  | .always x => M.Holds fun s => P.trig s b = true → P.ev s b x = true
  | .eventually _ | .leadsTo _ _ =>
    M.LiveHolds M.WFNext (fun s => P.liveTrig b s = true) (fun s => P.liveGoal b s = true)
  | .stable _ | .unchanged _ _ =>
    ∀ s t, M.Reach s → M.Next s t → P.stepOk b s t = true
  | .precedes p q =>
    ∀ s₀ s, M.init s₀ → M.PathWithin (fun x => P.both b p x = false) s₀ s → P.both b q s = false
  | .canReach g =>
    ∀ s, M.Reach s → P.trig s b = true →
      ∃ t, M.PathWithin (fun x => P.pres x b = true) s t ∧ P.ev t b g = true

/-- The property holds of `M`: at every binding of its binders. -/
def Property.Holds {α : Type} (P : Property) (M : LTS State α) : Prop :=
  ∀ b : List Nat, b.length = P.binders.length → P.HoldsAt M b

/-! ## The decision on a graph -/

/-- The most rows of entity `e` a state of the graph has. -/
def slotsIn (G : Graph State) (e : Nat) : Nat :=
  G.idx.foldl (fun m i => max m ((G.st i).rows e).length) 0

/-- The bindings the decision reads: per binder, a slot below `slotsIn`. -/
def Property.bindings (P : Property) (G : Graph State) : List (List Nat) :=
  cartesian (P.binders.map fun e => List.range (slotsIn G e))

/-- The form decided on the graph at one binding. -/
def Property.decideAt (P : Property) (G : Graph State) (b : List Nat) : Bool :=
  match P.kind with
  | .always x => G.allSt fun s => !P.trig s b || P.ev s b x
  | .eventually _ | .leadsTo _ _ => G.live (P.liveTrig b) (P.liveGoal b)
  | .stable _ | .unchanged _ _ => G.allEdges (P.stepOk b)
  | .precedes p q => G.avoid (P.both b p) (P.both b q)
  | .canReach g => G.canReach (fun s => P.trig s b) (fun s => P.pres s b) (fun s => P.ev s b g)

/-- The property decided on the graph: at every binding. -/
def Property.decide (P : Property) (G : Graph State) : Bool :=
  (P.bindings G).all (P.decideAt G)

/-! ## Soundness -/

theorem le_foldl_max {f : Nat → Nat} :
    ∀ (l : List Nat) (a : Nat), a ≤ l.foldl (fun m i => max m (f i)) a
  | [], _ => Nat.le_refl _
  | x :: l, a => Nat.le_trans (Nat.le_max_left a (f x)) (le_foldl_max l _)

theorem le_foldl_max_of_mem {f : Nat → Nat} :
    ∀ {l : List Nat} {x : Nat} (a : Nat), x ∈ l → f x ≤ l.foldl (fun m i => max m (f i)) a
  | y :: l, x, a, h => by
    simp only [List.foldl]
    rcases List.mem_cons.mp h with rfl | h
    · exact Nat.le_trans (Nat.le_max_right a (f x)) (le_foldl_max l _)
    · exact le_foldl_max_of_mem _ h

theorem rows_le_slotsIn {G : Graph State} {i : Nat} (hi : i < G.size) (e : Nat) :
    ((G.st i).rows e).length ≤ slotsIn G e :=
  le_foldl_max_of_mem (f := fun i => ((G.st i).rows e).length) 0
    (by simp [Graph.idx, hi])

theorem State.row_past {s : State} {e i : Nat} (h : (s.rows e).length ≤ i) :
    s.row e i = { ex := .absent, vals := [] } := by
  simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_none h]

theorem mem_cartesian_of {α : Type} :
    ∀ {ls : List (List α)} {l : List α} (h : l.length = ls.length),
      (∀ j (hj : j < l.length), l[j] ∈ ls[j]'(h ▸ hj)) → l ∈ cartesian ls
  | [], [], _, _ => by simp [cartesian]
  | xs :: rest, x :: l, h, hm => by
    simp only [List.length_cons, Nat.add_right_cancel_iff] at h
    simp only [cartesian, List.mem_flatMap, List.mem_map]
    refine ⟨x, hm 0 (by simp), l, mem_cartesian_of h fun j hj => ?_, rfl⟩
    exact hm (j + 1) (by simp [hj])

/-- A binding whose bound rows are all present in no reachable state: the form holds of it. -/
theorem holdsAt_of_noTrig {α : Type} {P : Property} {M : LTS State α} {b : List Nat}
    (h : ∀ s, M.Reach s → P.pres s b = false) : P.HoldsAt M b := by
  have ht : ∀ s, M.Reach s → P.trig s b = false := fun s hs => by simp [Property.trig, h s hs]
  unfold Property.HoldsAt
  split
  · intro s hs htr; rw [ht s hs] at htr; cases htr
  · rintro ρ hb - ⟨i, hi, -⟩
    rename_i heq
    simp only [Property.liveTrig, heq] at hi
    have := ht _ (hb.reach i)
    simp_all
  · rintro ρ hb - ⟨i, hi, -⟩
    rename_i heq
    simp only [Property.liveTrig, heq] at hi
    have := ht _ (hb.reach i)
    simp_all
  · intro s t hs _
    unfold Property.stepOk
    split <;> simp [ht s hs]
  · intro s t hs _
    unfold Property.stepOk
    split <;> simp [ht s hs]
  · intro s₀ s h0 hp
    simp [Property.both, ht s (hp.reach (.init h0))]
  · intro s hs htr; rw [ht s hs] at htr; cases htr

/-- **Soundness.** On a graph that is the system's, a property the graph decides holds of the
system, at every binding. -/
theorem Property.decide_sound {α : Type} {P : Property} {M : LTS State α} {G : Graph State}
    {inits : List State} {nxt : State → List State} (hG : G.ok inits nxt = true)
    (hinit : ∀ s, M.init s ↔ s ∈ inits) (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s)
    (hd : P.decide G = true) : P.Holds M := by
  intro b hlen
  by_cases hin : ∀ k (hk : k < b.length),
      b[k] < slotsIn G (P.binders[k]'(hlen ▸ hk))
  · -- A binding the decision reads.
    have hb : b ∈ P.bindings G := by
      refine mem_cartesian_of (by simpa using hlen) fun j hj => ?_
      simpa using hin j hj
    have hat : P.decideAt G b = true := List.all_eq_true.mp hd b hb
    unfold Property.decideAt at hat
    unfold Property.HoldsAt
    split <;> rename_i heq <;> simp only [heq] at hat
    · intro s hs htr
      have := Graph.allSt_sound hG hinit hnext hat s hs
      simpa [htr] using this
    · exact Graph.live_sound hG hinit hnext hat
    · exact Graph.live_sound hG hinit hnext hat
    · exact fun s t hs hst => Graph.allEdges_sound hG hinit hnext hat hs hst
    · exact fun s t hs hst => Graph.allEdges_sound hG hinit hnext hat hs hst
    · exact fun s₀ s h0 hp => Graph.avoidOk_sound hG hinit hnext hat h0 hp
    · exact fun s hs ht => Graph.canReach_sound hG hinit hnext hat hs ht
  · -- A binding past the graph's rows: never triggered.
    apply holdsAt_of_noTrig
    intro s hs
    obtain ⟨k, hk, hge⟩ : ∃ k, ∃ hk : k < b.length,
        ¬ b[k] < slotsIn G (P.binders[k]'(hlen ▸ hk)) := by
      refine Classical.byContradiction fun hno => hin fun k hk => ?_
      exact Classical.byContradiction fun hlt => hno ⟨k, hk, hlt⟩
    obtain ⟨i, hi, rfl⟩ := Graph.ok_reach hG hinit hnext hs
    have hle := rows_le_slotsIn hi (P.binders[k]'(hlen ▸ hk))
    have hrow : P.rows (G.st i) b k = { ex := .absent, vals := [] } := by
      unfold Property.rows
      rw [List.getD_eq_getElem?_getD, List.getD_eq_getElem?_getD,
        List.getElem?_eq_getElem (hlen ▸ hk), List.getElem?_eq_getElem hk]
      simp only [Option.getD_some]
      exact State.row_past (by omega)
    simp only [Property.pres, List.all_eq_false, List.mem_range]
    exact ⟨k, hlen ▸ hk, by simp [hrow]⟩

/-- `always`, `stable`, `unchanged` or `precedes`: the forms a refinement carries alone
(`Refines.check_always`, `Refines.check_stepProp`, `Refines.check_precedes`). -/
def PKind.isSafety : PKind → Bool
  | .always _ | .stable _ | .unchanged _ _ | .precedes _ _ => true
  | _ => false

/-- An `eventually` or a `leads_to`. -/
def PKind.isLive : PKind → Bool
  | .eventually _ | .leadsTo _ _ => true
  | _ => false

theorem liveHolds_of_holdsAt {α : Type} {P : Property} {M : LTS State α} {b : List Nat}
    (hk : P.kind.isLive = true) (h : P.HoldsAt M b) :
    M.LiveHolds M.WFNext (fun s => P.liveTrig b s = true) (fun s => P.liveGoal b s = true) := by
  unfold Property.HoldsAt at h
  split at h <;> rename_i heq <;> simp_all [PKind.isLive]

/-- A step that changes nothing meets `stable` and `unchanged`. -/
theorem Property.stepOk_refl (P : Property) (b : List Nat) (x : State) : P.stepOk b x x = true := by
  unfold Property.stepOk
  split
  · cases P.ev x b _ <;> simp
  · simp
  · rfl

/-! ## The deep model's successors -/

/-- The successors of `s` in `Model.lts`. -/
def Model.nextOf (M : Model) (m : Nat) (s : State) : List State := (M.succ m s).map Prod.snd

theorem Model.lts_next_iff (M : Model) (β : Bounds) (s t : State) :
    (M.lts β).Next s t ↔ t ∈ M.nextOf β.intMax s := by
  simp [LTS.Next, Model.lts, Model.nextOf]

theorem Model.lts_init_iff (M : Model) (β : Bounds) (s : State) :
    (M.lts β).init s ↔ s ∈ M.inits β := Iff.rfl

/-- The graph of `Model.lts` a search of `fuel` expansions numbers. -/
def Model.graph (M : Model) (β : Bounds) (fuel : Nat) : Graph State :=
  Graph.build (M.inits β) (M.nextOf β.intMax) fuel

/-- **The verdict of a model's property.** On a graph of `Model.lts` that `Graph.ok` accepts, a
property the graph decides holds of the model's transition system. -/
theorem Model.prop_sound {M : Model} {β : Bounds} {G : Graph State} {P : Property}
    (hG : G.ok (M.inits β) (M.nextOf β.intMax) = true) (hd : P.decide G = true) :
    P.Holds (M.lts β) :=
  Property.decide_sound hG (M.lts_init_iff β) (M.lts_next_iff β) hd

end RdraIsh.Deep
