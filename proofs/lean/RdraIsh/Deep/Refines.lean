import RdraIsh.Deep.LocalSound
import RdraIsh.Deep.Temporal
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

/-! ## Liveness: the variant and the side conditions (R14′, R15′)

What `rdra-ish refines` checks on its search of `L` before it carries `H`'s `eventually` and
`leads_to` verdicts (docs/theory/refinement.md, "Liveness under a variant"), each on the
steps of `namedLts L` from a list `I` of states that holds the reachable ones:

* `variantOk`: every step that changes the state and that `g` maps to a stutter lowers the
  measure `v` (`VariantCh`; Lemma P3 with the invariant `I`). The measure counts rows, so it is
  a natural number and never goes below zero;
* `imageMovesOk`: every step that changes the state and that `g` maps to a step of `H` changes
  the image (`ImageMoves`);
* `deadlockOk`: from every state of `I` whose image can move in `H`, `L` can move (R15).

`check_leadsTo` then carries a leads-to verdict of `H` under `WF_vars(Next)`, for any two state
predicates, to `L` under its own `WF_vars(Next)`, read through `π`; `check_leadsTo_changing`
carries it, without `deadlockOk`, to the behaviours of `L` that change state infinitely often.
Here `H`'s verdict is a hypothesis, for any two predicates; `check_prop_leadsTo` below takes it
from Lean's own decision of a property of `H`. -/

/-- A measure on the states of `L`: per term, an entity of `L` by index and a predicate on its
rows. -/
abbrev Measure := List (Nat × Expr)

/-- The number of present rows of entity `e` that meet `x`. -/
def countRows (s : State) (e : Nat) (x : Expr) : Nat :=
  ((s.rows e).filter fun r => r.ex == .present && x.eval r).length

/-- The value of `v` at `s`: its terms' counts, summed. -/
def Measure.value (v : Measure) (s : State) : Nat :=
  v.foldr (fun t acc => countRows s t.1 t.2 + acc) 0

/-- The step `(l, t)` of `L` from `s` meets `VariantCh`: it is no step of `namedLts`, `g` maps
it to a use case of `H`, it changes nothing, or it lowers `v`. -/
def variantStep (L : Model) (g : String → Option String) (v : Measure) (s : State)
    (lt : Label × State) : Bool :=
  match L.acts[lt.1.act]? with
  | none => true
  | some a => (g a.name).isSome || lt.2 == s || decide (v.value lt.2 < v.value s)

def variantOk (L : Model) (βL : Bounds) (g : String → Option String) (v : Measure)
    (I : List State) : Bool :=
  I.all fun s => (L.succ βL.intMax s).all (variantStep L g v s)

/-- The step `(l, t)` of `L` from `s` meets `ImageMoves`. -/
def movesStep (L : Model) (π : State → State) (g : String → Option String) (s : State)
    (lt : Label × State) : Bool :=
  match L.acts[lt.1.act]? with
  | none => true
  | some a => (g a.name).isNone || lt.2 == s || π lt.2 != π s

def imageMovesOk (L : Model) (βL : Bounds) (π : State → State) (g : String → Option String)
    (I : List State) : Bool :=
  I.all fun s => (L.succ βL.intMax s).all (movesStep L π g s)

/-- Some step of `namedLts M` leaves `s` for another state. -/
def movesAt (M : Model) (m : Nat) (s : State) : Bool :=
  (M.succ m s).any fun lt => lt.2 != s && (M.acts[lt.1.act]?).isSome

/-- From every state of `I` whose image can move in `H`, `L` can move. -/
def deadlockOk (L H : Model) (βL βH : Bounds) (π : State → State) (I : List State) : Bool :=
  I.all fun s => !movesAt H βH.intMax (π s) || movesAt L βL.intMax s

theorem moves_of_movesAt {M : Model} {β : Bounds} {s : State}
    (h : movesAt M β.intMax s = true) : (namedLts M β).Moves s := by
  simp only [movesAt, List.any_eq_true, Bool.and_eq_true, bne_iff_ne, ne_eq] at h
  obtain ⟨⟨l, t⟩, hmem, hne, hsome⟩ := h
  obtain ⟨a, ha⟩ := Option.isSome_iff_exists.mp hsome
  exact ⟨t, hne, a.name, l, a, hmem, ha, rfl⟩

theorem movesAt_of_moves {M : Model} {β : Bounds} {s : State}
    (h : (namedLts M β).Moves s) : movesAt M β.intMax s = true := by
  obtain ⟨t, hne, n, l, a, hmem, ha, -⟩ := h
  simp only [movesAt, List.any_eq_true, Bool.and_eq_true, bne_iff_ne, ne_eq]
  exact ⟨(l, t), hmem, hne, by simp [ha]⟩

theorem closed_of_check {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State}
    (h : check L H βL βH π g I = true) : closed L βL I = true := by
  rw [check_eq] at h
  simp only [Bool.and_eq_true] at h
  exact h.1.2

/-- **The variant (P3).** With a passing check, `variantOk` gives `VariantCh` of `v`'s value. -/
theorem variant_sound {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {v : Measure}
    (h : check L H βL βH π g I = true) (hv : variantOk L βL g v I = true) :
    VariantCh (namedLts L βL) g v.value := by
  rintro s n t hs ⟨l, a, hst, ha, rfl⟩ hne hg
  have hsI := reach_mem_of_closed (closed_of_check h) hs
  simp only [variantOk, List.all_eq_true] at hv
  have hok := hv s hsI (l, t) hst
  simp only [variantStep, ha, hg, Option.isSome_none, Bool.false_or, Bool.or_eq_true,
    beq_iff_eq, decide_eq_true_eq] at hok
  rcases hok with heq | hlt
  · exact absurd heq hne
  · exact hlt

/-- With a passing check, `imageMovesOk` gives `ImageMoves`. -/
theorem imageMoves_sound {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State}
    (h : check L H βL βH π g I = true) (hm : imageMovesOk L βL π g I = true) :
    ImageMoves (namedLts L βL) π g := by
  rintro s n t b hs ⟨l, a, hst, ha, rfl⟩ hne hg
  have hsI := reach_mem_of_closed (closed_of_check h) hs
  simp only [imageMovesOk, List.all_eq_true] at hm
  have hok := hm s hsI (l, t) hst
  simp only [movesStep, ha, hg, Option.isNone_some, Bool.false_or, Bool.or_eq_true,
    beq_iff_eq, bne_iff_ne, ne_eq] at hok
  rcases hok with heq | hne'
  · exact absurd heq hne
  · exact hne'

/-- With a passing check, `deadlockOk` gives the deadlock condition of R15. -/
theorem deadlock_sound {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State}
    (h : check L H βL βH π g I = true) (hd : deadlockOk L H βL βH π I = true) :
    ∀ s, (namedLts L βL).Reach s → (namedLts H βH).Moves (π s) → (namedLts L βL).Moves s := by
  intro s hs hmv
  have hsI := reach_mem_of_closed (closed_of_check h) hs
  simp only [deadlockOk, List.all_eq_true, Bool.or_eq_true, Bool.not_eq_true'] at hd
  rcases hd s hsI with hno | hyes
  · rw [movesAt_of_moves hmv] at hno
    cases hno
  · exact moves_of_movesAt hyes

/-- **Leads-to transfer (R15′).** With a passing check and the three side conditions, a
leads-to verdict of `H` under `WF_vars(Next)` holds of `L` under its own `WF_vars(Next)`, read
through `π`. `eventually(x)` is the case `p = trig`, `q = x` (D21). -/
theorem check_leadsTo {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {v : Measure}
    (h : check L H βL βH π g I = true) (hv : variantOk L βL g v I = true)
    (hm : imageMovesOk L βL π g I = true) (hd : deadlockOk L H βL βH π I = true)
    {p q : State → Prop} (hH : (namedLts H βH).LiveHolds (namedLts H βH).WFNext p q) :
    (namedLts L βL).LiveHolds (namedLts L βL).WFNext (fun s => p (π s)) (fun s => q (π s)) :=
  leadsTo_map_wfNext_ch (check_sound h) (variant_sound h hv) (imageMoves_sound h hm)
    (deadlock_sound h hd) hH

/-- **Leads-to transfer to the behaviours that never stop (R14′).** Without the deadlock
condition, the verdict holds of every behaviour of `L` that changes state infinitely often. -/
theorem check_leadsTo_changing {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {v : Measure}
    (h : check L H βL βH π g I = true) (hv : variantOk L βL g v I = true)
    (hm : imageMovesOk L βL π g I = true)
    {p q : State → Prop} (hH : (namedLts H βH).LiveHolds (namedLts H βH).WFNext p q) :
    (namedLts L βL).LiveHolds (fun ρ => InfOften (fun n => ρ (n + 1) ≠ ρ n))
      (fun s => p (π s)) (fun s => q (π s)) :=
  leadsTo_map_ch (check_sound h) (variant_sound h hv) (imageMoves_sound h hm) hH

/-! ## `H`'s properties, decided by Lean (#683, step 4)

`H`'s temporal properties (`Model.props`, `Deep/Temporal.lean`) decided on a graph of
`namedLts H βH` (`Graph.ok` with `namedNext`), and what each says of `L` with a passing check:

* `check_prop_leadsTo`, `check_prop_leadsTo_changing`: an `eventually` or `leads_to` that the
  graph decides holds of `L` under the side conditions, by R15′ and R14′, per binding, with the
  trigger, cause and goal Lean reads from the property (D21) through `π`. `H`'s verdict is no
  hypothesis: `Property.decide_sound` gives it.
* `check_always` (R2): `always(x)` read through `π` on every reachable state of `L`.
* `check_stepProp` (R3, with stutters): `stable` and `unchanged` read through `π` on every step
  of `L` from a reachable state, stutters included, since a step that leaves the image unchanged
  meets both (`Property.stepOk_refl`).
* `check_precedes`: `precedes(p, q)` read through `π` on every finite trace of `L`
  (`Refinement.precedes_map`). -/

/-- The successors of `s` in `namedLts M β`: those of `Model.succ` by a use case of `M.acts`. -/
def namedNext (M : Model) (m : Nat) (s : State) : List State :=
  ((M.succ m s).filter fun lt => (M.acts[lt.1.act]?).isSome).map Prod.snd

theorem namedLts_next_iff (M : Model) (β : Bounds) (s t : State) :
    (namedLts M β).Next s t ↔ t ∈ namedNext M β.intMax s := by
  simp only [LTS.Next, namedLts, namedNext, List.mem_map, List.mem_filter, Prod.exists]
  constructor
  · rintro ⟨n, l, a, hm, ha, -⟩
    exact ⟨l, t, ⟨hm, by simp [ha]⟩, rfl⟩
  · rintro ⟨l, t', ⟨hm, hs⟩, rfl⟩
    obtain ⟨a, ha⟩ := Option.isSome_iff_exists.mp hs
    exact ⟨a.name, l, a, hm, ha, rfl⟩

theorem namedLts_init_iff (M : Model) (β : Bounds) (s : State) :
    (namedLts M β).init s ↔ s ∈ M.inits β := Iff.rfl

/-- The graph of `namedLts M β` a search of `fuel` expansions numbers. -/
def namedGraph (M : Model) (β : Bounds) (fuel : Nat) : Graph State :=
  Graph.build (M.inits β) (namedNext M β.intMax) fuel

/-- A property decided on a graph of `namedLts H βH` holds of it. -/
theorem prop_holds {H : Model} {βH : Bounds} {G : Graph State} {P : Property}
    (hG : G.ok (H.inits βH) (namedNext H βH.intMax) = true) (hP : P.decide G = true) :
    P.Holds (namedLts H βH) :=
  Property.decide_sound hG (namedLts_init_iff H βH) (namedLts_next_iff H βH) hP

/-- **Leads-to transfer, decided (R15′).** With a passing check and the three side conditions,
an `eventually` or `leads_to` of `H` that Lean decides on a graph of `H` holds of `L` under
`L`'s `WF_vars(Next)`, at every binding, read through `π`. -/
theorem check_prop_leadsTo {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {v : Measure} {G : Graph State} {P : Property}
    (h : check L H βL βH π g I = true) (hv : variantOk L βL g v I = true)
    (hm : imageMovesOk L βL π g I = true) (hd : deadlockOk L H βL βH π I = true)
    (hG : G.ok (H.inits βH) (namedNext H βH.intMax) = true) (hP : P.decide G = true)
    (hk : P.kind.isLive = true) {b : List Nat} (hb : b.length = P.binders.length) :
    (namedLts L βL).LiveHolds (namedLts L βL).WFNext (fun s => P.liveTrig b (π s) = true)
      (fun s => P.liveGoal b (π s) = true) :=
  check_leadsTo h hv hm hd (liveHolds_of_holdsAt hk (prop_holds hG hP b hb))

/-- **Leads-to transfer, decided, to the behaviours that never stop (R14′).** -/
theorem check_prop_leadsTo_changing {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {v : Measure} {G : Graph State} {P : Property}
    (h : check L H βL βH π g I = true) (hv : variantOk L βL g v I = true)
    (hm : imageMovesOk L βL π g I = true)
    (hG : G.ok (H.inits βH) (namedNext H βH.intMax) = true) (hP : P.decide G = true)
    (hk : P.kind.isLive = true) {b : List Nat} (hb : b.length = P.binders.length) :
    (namedLts L βL).LiveHolds (fun ρ => InfOften (fun n => ρ (n + 1) ≠ ρ n))
      (fun s => P.liveTrig b (π s) = true) (fun s => P.liveGoal b (π s) = true) :=
  check_leadsTo_changing h hv hm (liveHolds_of_holdsAt hk (prop_holds hG hP b hb))

/-- **`always` transfer (R2).** With a passing check, an `always(x)` of `H` that Lean decides
holds of `L` read through `π`: on every reachable state of `L`, at every binding, where the
trigger holds of the image, `x` holds of it. -/
theorem check_always {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {G : Graph State} {P : Property} {x : PExpr}
    (h : check L H βL βH π g I = true)
    (hG : G.ok (H.inits βH) (namedNext H βH.intMax) = true) (hP : P.decide G = true)
    (hk : P.kind = .always x) {b : List Nat} (hb : b.length = P.binders.length) :
    (namedLts L βL).Holds fun s => P.trig (π s) b = true → P.ev (π s) b x = true := by
  have hH := prop_holds hG hP b hb
  unfold Property.HoldsAt at hH
  rw [hk] at hH
  exact check_holds h hH

/-- **`stable`, `unchanged` transfer (R3).** With a passing check, a `stable` or `unchanged` of
`H` that Lean decides holds of the image of every step of `L` from a reachable state, at every
binding, a stutter included. -/
theorem check_stepProp {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {G : Graph State} {P : Property}
    (h : check L H βL βH π g I = true)
    (hG : G.ok (H.inits βH) (namedNext H βH.intMax) = true) (hP : P.decide G = true)
    (hk : (∃ p, P.kind = .stable p) ∨ ∃ cs w, P.kind = .unchanged cs w)
    {b : List Nat} (hb : b.length = P.binders.length) {s t : State} {n : String}
    (hs : (namedLts L βL).Reach s) (hst : (namedLts L βL).step s n t) :
    P.stepOk b (π s) (π t) = true := by
  have hH := prop_holds hG hP b hb
  have hQ : StepHolds (namedLts H βH) (fun x _ y => P.stepOk b x y = true) := by
    intro x a y hx hxy
    unfold Property.HoldsAt at hH
    rcases hk with ⟨p, hk⟩ | ⟨cs, w, hk⟩ <;> rw [hk] at hH <;> exact hH x y hx ⟨a, hxy⟩
  exact stepHolds_map_refl (check_sound h) hQ (fun x _ => P.stepOk_refl b x) s n t hs hst

/-- **`precedes` transfer.** With a passing check, a `precedes(p, q)` of `H` that Lean decides
holds of `L` read through `π`: no finite trace of `L` whose images all fail `trig ∧ p` ends in
one of `trig ∧ q`, at every binding. -/
theorem check_precedes {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {I : List State} {G : Graph State} {P : Property}
    {p q : PExpr} (h : check L H βL βH π g I = true)
    (hG : G.ok (H.inits βH) (namedNext H βH.intMax) = true) (hP : P.decide G = true)
    (hk : P.kind = .precedes p q) {b : List Nat} (hb : b.length = P.binders.length)
    {s₀ s : State} (h0 : (namedLts L βL).init s₀)
    (hp : (namedLts L βL).PathWithin (fun x => P.both b p (π x) = false) s₀ s) :
    P.both b q (π s) = false := by
  have hH := prop_holds hG hP b hb
  unfold Property.HoldsAt at hH
  rw [hk] at hH
  have := precedes_map (check_sound h) (A := fun y => P.both b p y = true)
    (B := fun y => P.both b q y = true)
    (fun x₀ x hx0 px => by
      have := hH x₀ x hx0 (by simpa using px)
      simp [this])
    h0 (by simpa using hp)
  simpa using this

/-! ## The refinement by an invariant (Theorem R6)

`refines(..).invariant(..)` declares an invariant of `L`: per condition, an entity of `L` and a
predicate on its rows that every present row meets (`Inv`). `checkInv` is Theorem R6 with it, on
a list `U` of states of `L`: (R-init); every initial state meets the invariant and is in `U`;
from every state of `U` that meets it, every step reaches a state of `U` that meets it and
meets (R-step). `checkInv_sound` makes a passing check `RefinesReach`, whatever `U` is;
`lake exe refines-check` takes for `U` every state of `L` at the bounds whose absent rows hold
base values (`wfStates`), as `rdra-ish refines --bounded` enumerates them, and holds
Rust's bounded verdict to Lean's. `checkInv_reach` gives `Reach(L) ⊆ I`, and `checkInv_rule`
the transfer of a rule of `H` (R2), as `check_rule` does for the search. -/

/-- An invariant of `L`: per condition, an entity of `L` by index and a predicate on its rows. -/
abbrev Inv := List (Nat × Expr)

/-- Every present row of each condition's entity meets it. -/
def Inv.holds (I : Inv) (s : State) : Bool :=
  I.all fun t => (s.rows t.1).all fun r => r.ex != .present || t.2.eval r

/-- Theorem R6 with the invariant `inv`, on the states `U`. -/
def checkInv (L H : Model) (βL βH : Bounds) (π : State → State) (g : String → Option String)
    (inv : State → Bool) (U : List State) : Bool :=
  initOk L H βL βH π &&
  (L.inits βL).all (fun s => inv s && decide (s ∈ U)) &&
  U.all (fun s => !inv s || (L.succ βL.intMax s).all fun lt => inv lt.2 && decide (lt.2 ∈ U)) &&
  U.all (fun s => !inv s || (L.succ βL.intMax s).all (stepOk L H βH π g s))

/-- A step of `namedLts L` whose (R-step) check passes is a `StepOpt` of `H`. -/
theorem stepOpt_of_stepOk {L H : Model} {βH : Bounds} {π : State → State}
    {g : String → Option String} {s t : State} {l : Label} {a : Act}
    (ha : L.acts[l.act]? = some a) (hok : stepOk L H βH π g s (l, t) = true) :
    StepOpt (namedLts H βH) (π s) (g a.name) (π t) := by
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

/-- **Soundness of the check by an invariant.** A passing `checkInv` is a refinement of `H` by
`L` from the reachable states of `L`, by Theorem R6 with the invariant `· ∈ U ∧ inv ·`. -/
theorem checkInv_sound {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {inv : State → Bool} {U : List State}
    (h : checkInv L H βL βH π g inv U = true) :
    RefinesReach (namedLts L βL) (namedLts H βH) π g := by
  simp only [checkInv, initOk, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at h
  obtain ⟨⟨⟨hinit, hI0⟩, hclosed⟩, hsteps⟩ := h
  refine refinesReach_of_inv (I := fun s => s ∈ U ∧ inv s = true) ?_ ?_ ?_ ?_
  · intro s hs
    exact hinit s hs
  · intro s hs
    exact ⟨(hI0 s hs).2, (hI0 s hs).1⟩
  · rintro s n t ⟨hU, hinv⟩ ⟨l, a, hst, -, -⟩
    have hc := hclosed s hU
    simp only [hinv, Bool.not_true, Bool.false_or, List.all_eq_true, Bool.and_eq_true,
      decide_eq_true_eq] at hc
    exact ⟨(hc (l, t) hst).2, (hc (l, t) hst).1⟩
  · rintro s n t ⟨hU, hinv⟩ ⟨l, a, hst, ha, rfl⟩
    have hc := hsteps s hU
    simp only [hinv, Bool.not_true, Bool.false_or, List.all_eq_true] at hc
    exact stepOpt_of_stepOk ha (hc (l, t) hst)

/-- **`I ⊇ Reach`.** With a passing `checkInv`, every reachable state of `L` meets the
invariant. -/
theorem checkInv_reach {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {inv : State → Bool} {U : List State}
    (h : checkInv L H βL βH π g inv U = true) :
    (namedLts L βL).Holds (fun s => inv s = true) := by
  simp only [checkInv, initOk, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at h
  obtain ⟨⟨⟨-, hI0⟩, hclosed⟩, -⟩ := h
  have : (namedLts L βL).Holds (fun s => s ∈ U ∧ inv s = true) := by
    refine reach_of_inv ?_ ?_
    · intro s hs
      exact ⟨(hI0 s hs).2, (hI0 s hs).1⟩
    · rintro s n t ⟨hU, hinv⟩ ⟨l, a, hst, -, -⟩
      have hc := hclosed s hU
      simp only [hinv, Bool.not_true, Bool.false_or, List.all_eq_true, Bool.and_eq_true,
        decide_eq_true_eq] at hc
      exact ⟨(hc (l, t) hst).2, (hc (l, t) hst).1⟩
  exact fun s hs => (this s hs).2

/-- **Rule transfer through the invariant (R6, then R2).** With a passing `checkInv`, a state
rule of `H` that holds on a closed list of its states holds, read through `π`, on every
reachable state of `L`. -/
theorem checkInv_rule {L H : Model} {βL βH : Bounds} {π : State → State}
    {g : String → Option String} {inv : State → Bool} {U J : List State} {r : Rule}
    (h : checkInv L H βL βH π g inv U = true) (hc : closed H βH J = true)
    (hr : ruleOn H J r = true) :
    (namedLts L βL).Holds (fun s => H.ruleHolds (π s) r.body = true) := by
  refine holds_map (checkInv_sound h) (P := fun x => H.ruleHolds x r.body = true) ?_
  intro x hx
  simp only [ruleOn, List.all_eq_true] at hr
  exact hr x (reach_mem_of_closed hc hx)

/-- The rows a slot of entity `e` may hold in the states the bounded check by an invariant
ranges over, as `rdra-ish refines --bounded` enumerates them (`Pair::row_options`): absent with
every column and owner at base, present with any value of each column and any owner, deleted
with its columns at base and any owner. A column the lifecycle never reads has no values in the
deep model and keeps its base, as it has no variable in Rust's. -/
def rowOptions (β : Bounds) (e : Ent) : List Row :=
  let owners := cartesian (e.keys.map fun k =>
    (if k.optional then [none] else []) ++ (List.range (β.slots k.parent)).map some)
  let absent : Row := { ex := .absent, vals := e.baseVals, owners := e.keys.map (·.base) }
  -- A column of no declared value is one the lifecycle never reads (a key column, or an unread
  -- one): it keeps its base.
  let dom (c : Col) := match c.ty with
    | .enum [] => [c.base]
    | _ => c.domain β.intMax
  let present := (cartesian (e.cols.map dom)).flatMap fun vals =>
    owners.map fun os => ({ ex := .present, vals, owners := os } : Row)
  let deleted := owners.map fun os => ({ ex := .deleted, vals := e.baseVals, owners := os } : Row)
  absent :: (present ++ deleted)

/-- The number of states of `wfStates`, without building them. -/
def wfStatesSize (M : Model) (β : Bounds) : Nat :=
  M.ents.zipIdx.foldl (fun n (e, ei) => n * (rowOptions β e).length ^ β.slots ei) 1

/-- Every state of `M` at `β` whose rows are among `rowOptions`: the states the bounded check by
an invariant ranges over. -/
def wfStates (M : Model) (β : Bounds) : List State :=
  cartesian <| M.ents.zipIdx.map fun (e, ei) =>
    cartesian <| (List.range (β.slots ei)).map fun _ => rowOptions β e

end RdraIsh.Deep.Refines
