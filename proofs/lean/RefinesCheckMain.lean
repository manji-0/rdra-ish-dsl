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
that fails (R-step) (`failing`).

For each line the checker explores the low-level model by `Model.explore` and computes, by
`Refines.check` and its parts, the same three; it requires its search to have closed (`I`
holds the initial states and is closed under `Model.succ`) and each to equal the Rust one. By
`Refines.check_sound`, a line Lean accepts as refining is a refinement between the two models'
transition systems. It exits 0 when every line agrees, and there are lines that refine and
lines that fail, and names each line that differs with what differs. -/

open Lean RdraIsh.Deep RdraIsh.Deep.Refines

deriving instance FromJson for Proj

structure Rust where
  refines : Bool
  init : Bool
  failing : List String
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

def main (args : List String) : IO UInt32 := do
  let [path] := args | do
    IO.eprintln "usage: refines-check FILE"
    return 2
  let text ← IO.FS.readFile path
  let mut (n, refining, failing, bad) := (0, 0, 0, 0)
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
    match wrong with
    | [] => if verdict then refining := refining + 1 else failing := failing + 1
    | ws =>
      bad := bad + 1
      IO.eprintln s!"differs: {l.name}: {ws}"
  IO.println s!"refines-check: {n} pairs, {refining} refine, {failing} fail; {bad} differ"
  return if bad == 0 && refining > 0 && failing > 0 then 0 else 1
