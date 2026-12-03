import RdraIsh.Deep.LocalSound
import RdraIsh.Refinement

/-!
# The refinement check of two deep models (#683)

A checker for `L ⊑ʳ_{π,g} H` (`Refinement.lean::RefinesReach`) between two models of the deep
embedding, each as `namedLts` gives it a transition system with steps labelled by use-case
name: the instance of docs/theory/refinement.md that `rdra-ish refines` decides, written here
so that its verdict can be held to an independent one.

* `Proj` is a variable projection (Definition P): per entity of `H` the entity of `L` its rows
  are read from, per column of `H` the column of `L` it reads, or none for a column that keeps
  its base value (a column of `H` with no variable), and per key of `H` the key of `L`. A
  projected row keeps its slot, its existence and no run marks. `Proj.state` is `π`.
* `g` maps the name of a use case of `L` to one of `H`, or to `none` for a stutter (`label`).
* `check` takes a list `I` of states of `L` and asks, all by computation: (R-init) each initial
  state of `L` projects to an initial state of `H`; `I` holds the initial states of `L` and is
  closed under `Model.succ`; and every step `s →a t` from a state of `I` maps to a step of `H`
  by `g a` from `π(s)` to `π(t)` (`Model.succ` of `H`), or, when `g a = none`, has
  `π(t) = π(s)`.

`check_sound`: `check = true` gives `RefinesReach (namedLts L βL) (namedLts H βH) π g`, by the
local check of `Refinement.lean::refinesReach_of_inv` with the invariant `· ∈ I`. Through the
general theorems this transfers `H`'s safety verdicts (`check_holds`, from `holds_map`) and its
traces (`check_trace`, from `trace_map`). `I` may come from anywhere: `lake exe refines-check`
takes the states `Model.explore` reaches, and `check` itself confirms they are closed.
-/

namespace RdraIsh.Deep.Refines

open RdraIsh.Refinement

/-- A variable projection of states of `L` to states of `H`: per entity of `H`, by index, the
entity of `L` its rows are read from; per entity of `H`, per column, the column of `L` it reads
(`none`: the column keeps its base value); per entity of `H`, per key, the key of `L`. -/
structure Proj where
  ents : List Nat
  cols : List (List (Option Nat))
  keys : List (List Nat)
  deriving Repr

/-- The row of entity `hi` of `H` that row `r` of `L` projects to. -/
def Proj.row (p : Proj) (H : Model) (hi : Nat) (r : Row) : Row :=
  let cs := (H.ents[hi]?.map (·.cols)).getD []
  { ex := r.ex
    vals := cs.zipIdx.map fun (c, j) =>
      match (p.cols.getD hi []).getD j none with
      | some lj => r.get lj
      | none => c.base
    owners := (p.keys.getD hi []).map fun lk => r.owners.getD lk none
    runs := [] }

/-- `π`: per entity of `H`, the rows of the entity of `L` it is read from, each projected. -/
def Proj.state (p : Proj) (H : Model) (s : State) : State :=
  (List.range H.ents.length).map fun hi =>
    (s.getD (p.ents.getD hi 0) []).map (p.row H hi)

/-- The label map: per use-case name of `L`, the use case of `H` it maps to, or `none` for a
stutter. A name the list does not hold is a stutter. -/
def label (acts : List (String × Option String)) (n : String) : Option String :=
  (acts.lookup n).getD none

/-- The step `(l, t)` of `L` from `s` meets (R-step): a use case `L.acts` does not name is no
step of `namedLts`; one `g` maps to `b` is matched by a step of `H` by `b` from `π(s)` to
`π(t)`; a stutter leaves the image unchanged. -/
def stepOk (L H : Model) (βH : Bounds) (π : State → State) (g : String → Option String)
    (s : State) (lt : Label × State) : Bool :=
  match L.acts[lt.1.act]? with
  | none => true
  | some a =>
    match g a.name with
    | none => π lt.2 == π s
    | some b => (H.succ βH.intMax (π s)).any fun lt' =>
        (H.acts[lt'.1.act]?.map (·.name)) == some b && lt'.2 == π lt.2

/-- The check of `L ⊑ʳ_{π,g} H` on the candidate invariant `I`. -/
def check (L H : Model) (βL βH : Bounds) (π : State → State) (g : String → Option String)
    (I : List State) : Bool :=
  (L.inits βL).all (fun s => decide (π s ∈ H.inits βH)) &&
  (L.inits βL).all (fun s => decide (s ∈ I)) &&
  I.all (fun s => (L.succ βL.intMax s).all fun lt => decide (lt.2 ∈ I)) &&
  I.all (fun s => (L.succ βL.intMax s).all (stepOk L H βH π g s))

/-- **Soundness.** A passing check is a refinement of `H` by `L` from the reachable states of
`L`, under `π` and `g`, between the transition systems the deep semantics gives the two models
with steps labelled by use-case name. -/
theorem check_sound {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State}
    (h : check L H βL βH π g I = true) :
    RefinesReach (namedLts L βL) (namedLts H βH) π g := by
  simp only [check, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at h
  obtain ⟨⟨⟨hinit, hI0⟩, hclosed⟩, hsteps⟩ := h
  refine refinesReach_of_inv (I := fun s => s ∈ I) ?_ ?_ ?_ ?_
  · intro s hs
    exact hinit s hs
  · intro s hs
    exact hI0 s hs
  · rintro s n t hs ⟨l, a, hst, -, -⟩
    exact hclosed s hs (l, t) hst
  · rintro s n t hs ⟨l, a, hst, ha, rfl⟩
    have hok := hsteps s hs (l, t) hst
    simp only [stepOk, ha] at hok
    cases hg : g a.name with
    | none =>
      rw [hg] at hok
      exact (beq_iff_eq.mp hok)
    | some b =>
      rw [hg] at hok
      obtain ⟨⟨l', t'⟩, hmem, hmatch⟩ := List.any_eq_true.mp hok
      simp only [Bool.and_eq_true, beq_iff_eq] at hmatch
      obtain ⟨hname, rfl⟩ := hmatch
      cases ha' : H.acts[l'.act]? with
      | none => rw [ha'] at hname; cases hname
      | some a' =>
        rw [ha'] at hname
        simp only [Option.map_some, Option.some.injEq] at hname
        exact ⟨l', a', hmem, ha', hname⟩

/-- **Safety transfer.** With a passing check, a state predicate that holds on every reachable
state of `H` holds, read through `π`, on every reachable state of `L` (R2). -/
theorem check_holds {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State}
    (h : check L H βL βH π g I = true) {P : State → Prop} (hP : (namedLts H βH).Holds P) :
    (namedLts L βL).Holds (fun s => P (π s)) :=
  holds_map (check_sound h) hP

/-- **Traces.** With a passing check, a trace of `L` from a reachable state maps to the trace
of `H` by its mapped use cases, the stutters removed (R4). -/
theorem check_trace {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State}
    (h : check L H βL βH π g I = true) {s t : State} {as : List String}
    (hs : (namedLts L βL).Reach s) (htr : Trace (namedLts L βL) s as t) :
    Trace (namedLts H βH) (π s) (as.filterMap g) (π t) :=
  trace_map (check_sound h) hs htr

/-! ## What the comparison reads

Not part of the verdict: the parts of `check`, apart, so that `lake exe refines-check` can say
which part a disagreement with the Rust checker is in. -/

/-- (R-init) alone. -/
def initOk (L H : Model) (βL βH : Bounds) (π : State → State) : Bool :=
  (L.inits βL).all fun s => decide (π s ∈ H.inits βH)

/-- `I` holds the initial states of `L` and is closed under its steps. -/
def closed (L : Model) (βL : Bounds) (I : List State) : Bool :=
  (L.inits βL).all (fun s => decide (s ∈ I)) &&
  I.all fun s => (L.succ βL.intMax s).all fun lt => decide (lt.2 ∈ I)

/-- The names of the use cases of `L` with a step from a state of `I` that fails (R-step). -/
def failing (L H : Model) (βL βH : Bounds) (π : State → State) (g : String → Option String)
    (I : List State) : List String :=
  (I.flatMap fun s => ((L.succ βL.intMax s).filter (!stepOk L H βH π g s ·)).filterMap
    fun lt => L.acts[lt.1.act]?.map (·.name)).eraseDups

/-- `check` is the conjunction of its parts. -/
theorem check_eq (L H : Model) (βL βH : Bounds) (π : State → State)
    (g : String → Option String) (I : List State) :
    check L H βL βH π g I =
      (initOk L H βL βH π && closed L βL I &&
        I.all (fun s => (L.succ βL.intMax s).all (stepOk L H βH π g s))) := by
  simp only [check, initOk, closed, Bool.and_assoc]

/-! ## Transfer: `H`'s verdicts read on `L`

What `rdra-ish refines` reports after a passing check (docs/theory/refinement.md, "What
transfers and what does not"): a state rule (D16) that holds on every reachable state of `H`
holds of every reachable state of `L` read through `π` (R2), and an `after` assertion (D17)
that holds on `H` holds of the image of every step of `L` mapped to its use case that changes
the image (R3a). `H`'s verdict is taken on a list `J` of its states that holds its initial
states and is closed under `Model.succ` (`closed H βH J`), as `Model.explore` gives it; the
transfer needs nothing else of `J`. -/

/-- A list that holds the initial states of `M` and is closed under its steps holds every
reachable state of `namedLts M β`. -/
theorem reach_mem_of_closed {M : Model} {β : Bounds} {J : List State}
    (hc : closed M β J = true) {s : State} (hs : (namedLts M β).Reach s) : s ∈ J := by
  simp only [closed, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at hc
  obtain ⟨hinit, hstep⟩ := hc
  induction hs with
  | init h => exact hinit _ h
  | @step x n y _ hxy ih =>
    obtain ⟨l, a, hmem, -, -⟩ := hxy
    exact hstep x ih (l, y) hmem

/-- The state rule `r` holds on every state of `J`: `H`'s verdict on `r`. -/
def ruleOn (M : Model) (J : List State) (r : Rule) : Bool :=
  J.all fun s => M.ruleHolds s r.body

/-- The `after` assertion `A` holds after every step from `x` of its use case's last action
that changes the state (D17), as `Model.afterBroken` reads it. -/
def afterAt (M : Model) (m : Nat) (A : After) (x : State) : Bool :=
  match M.anchorAct A.anchor with
  | some an => (M.succ m x).all fun lt =>
      !(M.lastStepOf lt.1 A.anchor && lt.2 != x) || M.afterHolds x lt.2 lt.1 an A
  | none => true

/-- `A` holds after every such step from a state of `J`: `H`'s verdict on `A`. -/
def afterOn (M : Model) (m : Nat) (J : List State) (A : After) : Bool :=
  J.all (afterAt M m A)

/-- **Rule transfer (R2).** With a passing check, a state rule of `H` that holds on a closed
list of its states holds, read through `π`, on every reachable state of `L`. -/
theorem check_rule {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I J : List State} {r : Rule}
    (h : check L H βL βH π g I = true) (hc : closed H βH J = true)
    (hr : ruleOn H J r = true) :
    (namedLts L βL).Holds (fun s => H.ruleHolds (π s) r.body = true) := by
  refine check_holds h (P := fun x => H.ruleHolds x r.body = true) ?_
  intro x hx
  simp only [ruleOn, List.all_eq_true] at hr
  exact hr x (reach_mem_of_closed hc hx)

/-- **`after` transfer (R3a).** With a passing check and an `after` assertion `A` that holds on
a closed list of states of `H`: every step `s →a t` of `L` from a reachable state, mapped to
`b`, that changes the image has a step of `H` by `b` from `π(s)` to `π(t)`, and `A` holds after
every step of its use case from `π(s)` to `π(t)`: on the image of `t`, with the rows such a
step binds. -/
theorem check_after {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I J : List State} {A : After}
    (h : check L H βL βH π g I = true) (hc : closed H βH J = true)
    (hA : afterOn H βH.intMax J A = true)
    {s t : State} {l : Label} {a : Act} {b : String}
    (hs : (namedLts L βL).Reach s) (hst : (l, t) ∈ L.succ βL.intMax s)
    (ha : L.acts[l.act]? = some a) (hg : g a.name = some b) (hne : π t ≠ π s) :
    (∃ l' a', (l', π t) ∈ H.succ βH.intMax (π s) ∧ H.acts[l'.act]? = some a' ∧ a'.name = b) ∧
      ∀ l', (l', π t) ∈ H.succ βH.intMax (π s) → H.lastStepOf l' A.anchor = true →
        ∀ an, H.anchorAct A.anchor = some an → H.afterHolds (π s) (π t) l' an A = true := by
  have hr := check_sound h
  have hstep : (namedLts L βL).step s a.name t := ⟨l, a, hst, ha, rfl⟩
  have himg := hr.2 s a.name t hs hstep
  rw [hg] at himg
  refine ⟨himg, ?_⟩
  intro l' hl' hlast an han
  have hx : π s ∈ J := reach_mem_of_closed hc (reach_map hr hs)
  simp only [afterOn, List.all_eq_true] at hA
  have hat := hA (π s) hx
  simp only [afterAt, han, List.all_eq_true] at hat
  have := hat (l', π t) hl'
  have hb : (π t != π s) = true := bne_iff_ne.mpr hne
  simpa [hlast, hb] using this

end RdraIsh.Deep.Refines
