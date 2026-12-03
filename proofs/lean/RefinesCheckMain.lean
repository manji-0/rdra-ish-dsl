import Lean.Data.Json
import RdraIsh.Deep.Json
import RdraIsh.Deep.Refines

/-! `lake exe refines-check FILE`: hold `rdra-ish refines` to the Lean checker of
`RdraIsh/Deep/Refines.lean`.

Each line of FILE is one model pair at one bound, as the Rust test `dump_refinement_pairs`
writes it: `name`; `low` and `high` (each a `Deep.Model`) with their slots per entity and the
shared `intMax`; the projection `proj` and the label map `acts` (per use-case name of the
low-level model, the one of the high-level model or `null` for a stutter); and the Rust
checker's verdict: `refines`, whether (R-init) held (`init`), and the use cases with a step
that fails (R-step) (`failing`); and its transfer: the state rules and `after` assertions of the
high-level model that its search finds holding (`holds`) and broken (`broken`), and those
`refines` reports as holding of the low-level model through `π` (`transferred`).

For each line the checker explores the low-level model by `Model.explore` and computes, by
`Refines.check` and its parts, the same three; it requires its search to have closed (`I`
holds the initial states and is closed under `Model.succ`) and each to equal the Rust one. By
`Refines.check_sound`, a line Lean accepts as refining is a refinement between the two models'
transition systems.

It also explores the high-level model and decides each of its checks there (`Refines.ruleOn`,
`Refines.afterOn`); the two lists must be Rust's, and the transferred ones exactly those that
hold, when the pair refines, and none otherwise. By `Refines.check_rule` and
`Refines.check_after` each transferred check then holds of the low-level model; as a check of
those theorems on data, each is also read directly on the explored states of the low-level
model (`direct`).

The high-level model's temporal properties (`Model.props`) Lean decides itself, by
`Property.decide` on the graph of `namedLts H` (`Refines.namedGraph`, checked by `Graph.ok`), so
that by `Refines.prop_holds` each it finds holding holds of `H`. Its verdicts must be Rust's: on
the `always`, `stable`, `unchanged` and `precedes` properties (`propHolds`, `propBroken`), and on
the `eventually` and `leads_to` ones under `WF_vars(Next)` (`liveHolds`, `liveBroken`). The
safety ones `refines` transfers (`propTransferred`) must be all that hold when the pair refines,
none otherwise; by `Refines.check_always`, `Refines.check_stepProp` and
`Refines.check_precedes` each then holds of `L` through `π`, and each is also decided directly
on the image of the low-level model's graph (`direct`).

A line with a `variant` (per condition, an entity of the low-level model and a predicate on
its rows) carries Rust's side conditions of the liveness transfer, which Lean recomputes on its
own search by `Refines.variantOk`, `Refines.imageMovesOk` and `Refines.deadlockOk`; each must be
Rust's. The liveness properties `refines` transfers must then be exactly what
`Refines.check_prop_leadsTo` licenses of Lean's own verdicts on `H`, all those that hold when
the pair refines and the three conditions hold (`live`), and what
`Refines.check_prop_leadsTo_changing` licenses when only the deadlock condition fails
(`liveChanging`); none otherwise, and none without a variant. Each transferred under
`WF_vars(Next)` is also decided directly on the low-level model's graph, its trigger and goal
read through `π`, by `Graph.live`.

It exits 0 when every line agrees, and there are lines that refine and lines that fail, and
names each line that differs with what differs. -/

open Lean RdraIsh.Deep RdraIsh.Deep.Refines

deriving instance FromJson for Proj

structure Rust where
  refines : Bool
  init : Bool
  failing : List String
  /-- The checks of the high-level model its own search finds holding, and broken. -/
  holds : List String
  broken : List String
  /-- The checks `refines` reports as holding of the low-level model through `π`. -/
  transferred : List String
  /-- With a variant: the side conditions of the liveness transfer on Rust's search. -/
  variantOk : Option Bool
  imageMoves : Option Bool
  deadlockFree : Option Bool
  /-- The liveness properties of the high-level model that hold under `WF_vars(Next)`, and
  those it breaks there. -/
  liveHolds : List String
  liveBroken : List String
  /-- Its `always`, `stable`, `unchanged` and `precedes` properties that hold, those broken,
  and those `refines` transfers. -/
  propHolds : List String
  propBroken : List String
  propTransferred : List String
  /-- Those `refines` transfers under `WF_vars(Next)` of the low-level model (R15′), and to
  its behaviours that never stop (R14′). -/
  live : List String
  liveChanging : List String
  deriving FromJson

structure Line where
  name : String
  low : Model
  high : Model
  lowSlots : List Nat
  highSlots : List Nat
  intMax : Nat
  proj : Proj
  acts : List (String × Option String)
  variant : Option Measure
  rust : Rust
  deriving FromJson

/-- The search's bound on expansions: past it the search has not closed, which is reported. -/
def fuel : Nat := 100000

/-- What Lean decides of the line: the verdict, (R-init), the failing use cases, sorted, and
whether its search closed. -/
def decideLine (l : Line) : Bool × Bool × List String × Bool := Id.run do
  let βL : Bounds := { slots := fun i => l.lowSlots.getD i 0, intMax := l.intMax }
  let βH : Bounds := { slots := fun i => l.highSlots.getD i 0, intMax := l.intMax }
  let π := l.proj.state l.high
  let g := label l.acts
  let I := l.low.explore βL fuel
  let verdict := check l.low l.high βL βH π g I
  let fails := (failing l.low l.high βL βH π g I).mergeSort (· ≤ ·)
  return (verdict, initOk l.low l.high βL βH π, fails, closed l.low βL I)

/-- The checks of `H` by name: its written rules and key rules, then its `after` assertions. -/
def highNames (H : Model) : List String :=
  (H.rules ++ H.keyRules).map (·.name) ++ H.afters.map (·.name)

/-- What Lean decides of the transfer: the checks of `H` that hold on `J`, those that do not,
and those that transfer (all that hold, when `L` refines `H`; by `Refines.check_rule` and
`Refines.check_after` each holds of `L` through `π`). -/
def transferOf (H : Model) (βH : Bounds) (J : List State) (verdict : Bool) :
    List String × List String × List String :=
  let rules := (H.rules ++ H.keyRules).map fun r => (r.name, ruleOn H J r)
  let afters := H.afters.map fun A => (A.name, afterOn H βH.intMax J A)
  let all := rules ++ afters
  let holds := (all.filter (·.2)).map (·.1)
  let broken := (all.filter (!·.2)).map (·.1)
  (holds, broken, if verdict then holds else [])

/-- The check named `n` of `H` read directly on the states `I` of `L` through `π`, apart from
the theorems: a rule on the image of every state; an `after` after every step of `H` of its
use case from the image of a step of `L` mapped to that use case that changes the image.
`none` when `H` has no check by that name. -/
def direct (L H : Model) (βL βH : Bounds) (π : State → State) (g : String → Option String)
    (I : List State) (n : String) : Option Bool :=
  match (H.rules ++ H.keyRules).find? (·.name == n) with
  | some r => some (I.all fun s => H.ruleHolds (π s) r.body)
  | none =>
    (H.afters.find? (·.name == n)).map fun A =>
      match H.anchorAct A.anchor with
      | none => true
      | some an =>
        I.all fun s => (L.succ βL.intMax s).all fun lt =>
          match L.acts[lt.1.act]? with
          | none => true
          | some a =>
            g a.name != some an.name || π lt.2 == π s ||
              (H.succ βH.intMax (π s)).all fun lt' =>
                lt'.2 != π lt.2 || !H.lastStepOf lt'.1 A.anchor ||
                  H.afterHolds (π s) (π lt.2) lt'.1 an A

def sorted (xs : List String) : List String := xs.mergeSort (· ≤ ·)

/-- How the transfer of line `l` differs from Lean's, one entry per part. -/
def transferDiffers (l : Line) (verdict : Bool) : List String := Id.run do
  let βL : Bounds := { slots := fun i => l.lowSlots.getD i 0, intMax := l.intMax }
  let βH : Bounds := { slots := fun i => l.highSlots.getD i 0, intMax := l.intMax }
  let J := l.high.explore βH fuel
  let mut wrong : List String := []
  if !closed l.high βH J then
    wrong := wrong ++ [s!"Lean's search of the high-level model did not close within {fuel} expansions"]
  let (holds, broken, moved) := transferOf l.high βH J verdict
  if sorted holds != sorted l.rust.holds || sorted broken != sorted l.rust.broken then
    wrong := wrong ++ [s!"H verdict: Lean holds {sorted holds} broken {sorted broken}, Rust holds {sorted l.rust.holds} broken {sorted l.rust.broken}"]
  if sorted moved != sorted l.rust.transferred then
    wrong := wrong ++ [s!"transferred: Lean {sorted moved}, Rust {sorted l.rust.transferred}"]
  -- `H`'s properties, decided by Lean on the graph of `namedLts H`.
  let GH := namedGraph l.high βH fuel
  if !GH.ok (l.high.inits βH) (namedNext l.high βH.intMax) then
    wrong := wrong ++ [s!"Lean's graph of the high-level model is not its system"]
  let π := l.proj.state l.high
  let safe := l.high.props.filter (·.kind.isSafety)
  let pHolds := (safe.filter (·.decide GH)).map (·.name)
  let pBroken := (safe.filter (!·.decide GH)).map (·.name)
  if sorted pHolds != sorted l.rust.propHolds || sorted pBroken != sorted l.rust.propBroken then
    wrong := wrong ++ [s!"H properties: Lean holds {sorted pHolds} broken {sorted pBroken}, Rust holds {sorted l.rust.propHolds} broken {sorted l.rust.propBroken}"]
  let pMoved := if verdict then pHolds else []
  if sorted pMoved != sorted l.rust.propTransferred then
    wrong := wrong ++ [s!"properties transferred: Lean {sorted pMoved}, Rust {sorted l.rust.propTransferred}"]
  -- Each property Rust reports transferred, decided directly on the image of `L`'s graph.
  let GL := namedGraph l.low βL fuel
  let image : RdraIsh.Graph State := { GL with states := GL.states.map π }
  for n in l.rust.propTransferred do
    match safe.find? (·.name == n) with
    | some P => if !P.decide image then
        wrong := wrong ++ [s!"direct: {n} does not hold of the low-level model through π"]
    | none => wrong := wrong ++ [s!"direct: the high-level model has no property {n}"]
  -- Every check Rust reports transferred, read directly on the low-level model's states.
  let I := l.low.explore βL fuel
  for n in l.rust.transferred do
    match direct l.low l.high βL βH π (label l.acts) I n with
    | some true => pure ()
    | some false => wrong := wrong ++ [s!"direct: {n} does not hold of the low-level model through π"]
    | none => wrong := wrong ++ [s!"direct: the high-level model has no check {n}"]
  return wrong

/-- How the liveness side of line `l` differs from Lean's, one entry per part. -/
def liveDiffers (l : Line) (verdict : Bool) : List String := Id.run do
  let βL : Bounds := { slots := fun i => l.lowSlots.getD i 0, intMax := l.intMax }
  let βH : Bounds := { slots := fun i => l.highSlots.getD i 0, intMax := l.intMax }
  let π := l.proj.state l.high
  let g := label l.acts
  let mut wrong : List String := []
  -- `H`'s liveness verdicts, decided by Lean on the graph of `namedLts H`.
  let GH := namedGraph l.high βH fuel
  let live := l.high.props.filter (·.kind.isLive)
  let holds := (live.filter (·.decide GH)).map (·.name)
  let broken := (live.filter (!·.decide GH)).map (·.name)
  if sorted holds != sorted l.rust.liveHolds || sorted broken != sorted l.rust.liveBroken then
    wrong := wrong ++ [s!"H liveness: Lean holds {sorted holds} broken {sorted broken}, Rust holds {sorted l.rust.liveHolds} broken {sorted l.rust.liveBroken}"]
  match l.variant with
  | none =>
    if l.rust.variantOk.isSome || l.rust.imageMoves.isSome || l.rust.deadlockFree.isSome then
      wrong := wrong ++ ["variant: Rust reports side conditions for a pair without a variant"]
    if !l.rust.live.isEmpty || !l.rust.liveChanging.isEmpty then
      wrong := wrong ++ [s!"live transferred without a variant: {l.rust.live} {l.rust.liveChanging}"]
  | some v =>
    let I := l.low.explore βL fuel
    let vOk := variantOk l.low βL g v I
    let mOk := imageMovesOk l.low βL π g I
    let dOk := deadlockOk l.low l.high βL βH π I
    if l.rust.variantOk != some vOk then
      wrong := wrong ++ [s!"variant: Lean {vOk}, Rust {l.rust.variantOk}"]
    if l.rust.imageMoves != some mOk then
      wrong := wrong ++ [s!"image moves: Lean {mOk}, Rust {l.rust.imageMoves}"]
    if l.rust.deadlockFree != some dOk then
      wrong := wrong ++ [s!"deadlock: Lean {dOk}, Rust {l.rust.deadlockFree}"]
    -- What `check_prop_leadsTo` and `check_prop_leadsTo_changing` license of Lean's own
    -- verdicts on `H`.
    let base := verdict && vOk && mOk
    let wf := if base && dOk then holds else []
    let ch := if base && !dOk then holds else []
    if sorted wf != sorted l.rust.live then
      wrong := wrong ++ [s!"live transferred: Lean {sorted wf}, Rust {sorted l.rust.live}"]
    if sorted ch != sorted l.rust.liveChanging then
      wrong := wrong ++ [s!"live transferred to endless behaviours: Lean {sorted ch}, Rust {sorted l.rust.liveChanging}"]
    -- Each transferred under `WF_vars(Next)`, decided directly on `L`'s graph through `π`.
    let GL := namedGraph l.low βL fuel
    for n in l.rust.live do
      match live.find? (·.name == n) with
      | some P =>
        let ok := (P.bindings GH).all fun b =>
          GL.live (fun s => P.liveTrig b (π s)) (fun s => P.liveGoal b (π s))
        if !ok then
          wrong := wrong ++ [s!"direct: {n} does not hold of the low-level model under WF_vars(Next) through π"]
      | none => wrong := wrong ++ [s!"direct: the high-level model has no liveness property {n}"]
  return wrong

def main (args : List String) : IO UInt32 := do
  let [path] := args | do
    IO.eprintln "usage: refines-check FILE"
    return 2
  let text ← IO.FS.readFile path
  let mut (n, refining, failing, bad) := (0, 0, 0, 0)
  let mut (moved, kept) := (0, 0)
  let mut (variants, variantFails, stills, stucks, liveMoved) := (0, 0, 0, 0, 0)
  let mut (propsMoved, liveDecided) := (0, 0)
  for raw in text.splitOn "\n" do
    if raw.isEmpty then continue
    let l ← match Json.parse raw >>= fromJson? (α := Line) with
      | .ok l => pure l
      | .error e => do
        IO.eprintln s!"refines-check: a line does not parse: {e}"
        return 1
    n := n + 1
    let (verdict, init, fails, done) := decideLine l
    let want := l.rust.failing.mergeSort (· ≤ ·)
    let mut wrong : List String := []
    if !done then
      wrong := wrong ++ [s!"Lean's search did not close within {fuel} expansions"]
    if verdict != l.rust.refines then
      wrong := wrong ++ [s!"verdict: Lean {verdict}, Rust {l.rust.refines}"]
    if init != l.rust.init then
      wrong := wrong ++ [s!"R-init: Lean {init}, Rust {l.rust.init}"]
    if fails != want then
      wrong := wrong ++ [s!"failing use cases: Lean {fails}, Rust {want}"]
    wrong := wrong ++ transferDiffers l verdict
    wrong := wrong ++ liveDiffers l verdict
    if l.variant.isSome then variants := variants + 1
    if l.rust.variantOk == some false then variantFails := variantFails + 1
    if l.rust.imageMoves == some false then stills := stills + 1
    if l.rust.deadlockFree == some false then stucks := stucks + 1
    liveMoved := liveMoved + l.rust.live.length + l.rust.liveChanging.length
    propsMoved := propsMoved + l.rust.propTransferred.length
    liveDecided := liveDecided + l.rust.liveHolds.length + l.rust.liveBroken.length
    moved := moved + l.rust.transferred.length
    kept := kept + l.rust.broken.length
    match wrong with
    | [] => if verdict then refining := refining + 1 else failing := failing + 1
    | ws =>
      bad := bad + 1
      IO.eprintln s!"differs: {l.name}: {ws}"
  IO.println s!"refines-check: {n} pairs, {refining} refine, {failing} fail; {moved} checks transferred, {kept} broken on the high-level model; {variants} with a variant, {variantFails} failing it, {stills} with a mapped step that leaves the image, {stucks} that stop where the high-level model moves; {liveDecided} liveness properties of the high-level model decided, {liveMoved} transferred; {propsMoved} always, stable, unchanged or precedes transferred; {bad} differ"
  return if bad == 0 && refining > 0 && failing > 0 && variantFails > 0 && liveMoved > 0 &&
    propsMoved > 0 then 0 else 1
