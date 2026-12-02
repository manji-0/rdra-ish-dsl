import Lean.Data.Json
import Std.Data.HashMap
import Std.Data.HashSet
import RdraIsh.Deep.Json

/-! `lake exe deep-check FILE`: hold the Rust builder's runs to the deep embedding's semantics.

Each line of FILE is one model at one bound, as the Rust test `dump_deep_models` writes it:
`name`, `slots` (per entity), `intMax`, `model` (a `Deep.Model`), and the builder's whole run
decoded to deep states: `initial`, `states`, `edges` (`[from, [use case, to]]`, by index in
`states`) and `violated` (the names of rules and `after` assertions). For each line the checker computes, from `model` alone,

- the initial states `Model.inits`,
- the states a breadth-first search by `Model.succ` reaches, and its labelled edges, the
  label's action named by `Model.acts`, and
- the rules, written and `Model.keyRules`, that some reached state breaks (`Model.ruleHolds`),
  and the `after` assertions that some step from a reached state breaks (`Model.afterBroken`),

and requires each to equal the builder's. `Model.lts` is defined by `Model.inits` and
`Model.succ`, so an accepted line says the builder's run of that model is the transition
system the deep embedding gives it, with the same violated rules and assertions. It exits 0 when every line
agrees and there is at least one, and names each line that differs with what differs. -/

open Lean RdraIsh.Deep

structure Line where
  name : String
  slots : List Nat
  intMax : Nat
  model : Model
  initial : List State
  states : List State
  edges : List (Nat × String × Nat)
  violated : List String
  deriving FromJson

/-- The differences between the builder's run and the deep semantics, at most a few each. -/
def check (l : Line) : List String := Id.run do
  let M := l.model
  let β : Bounds := { slots := fun i => l.slots.getD i 0, intMax := l.intMax }
  let mut wrong : List String := []
  -- The builder's states, by id.
  let ids : Std.HashMap State Nat := l.states.zipIdx.foldl (fun m (s, i) => m.insert s i) {}
  if ids.size != l.states.length then
    wrong := wrong ++ [s!"{l.states.length} states of the builder, {ids.size} distinct"]
  let inits := M.inits β
  let want : Std.HashSet State := l.initial.foldl (·.insert ·) {}
  let got : Std.HashSet State := inits.foldl (·.insert ·) {}
  if got.size != want.size || got.toList.any (!want.contains ·) then
    wrong := wrong ++ [s!"initial states: {got.size} by Model.inits, {want.size} of the builder"]
  -- The search by `Model.succ`, every reached state looked up among the builder's.
  let mut seen : Std.HashSet State := got
  let mut queue := got.toList
  let mut edges : Std.HashSet (Nat × String × Nat) := {}
  let mut outside : List State := []
  let mut steps := 0
  while !queue.isEmpty && outside.isEmpty && steps ≤ l.states.length do
    let s := queue.head!
    queue := queue.tail
    steps := steps + 1
    match ids.get? s with
    | none => outside := [s]
    | some f =>
      for (lab, t) in M.succ β.intMax s do
        match ids.get? t with
        | none => outside := outside ++ [t]
        | some to =>
          -- A split step's label is its split use case and `1000 + n` for step `n`
          -- (`Model.splitSucc`); any other label's action is one of `Model.acts`.
          let name := match lab.slot2 with
            | some k =>
              if k ≥ 1000 then
                ((M.splits[lab.act]?.bind (·.steps[k - 1000]?)).map (·.name)).getD "?"
              else (M.acts[lab.act]?.map (·.name)).getD "?"
            | none => (M.acts[lab.act]?.map (·.name)).getD "?"
          edges := edges.insert (f, name, to)
        if !seen.contains t then
          seen := seen.insert t
          queue := queue ++ [t]
  if !outside.isEmpty then
    wrong := wrong ++ [s!"a state Model.succ reaches that the builder does not: {repr outside.head!}"]
  else if seen.size != ids.size then
    wrong := wrong ++ [s!"states: {seen.size} by Model.succ, {ids.size} of the builder"]
  else
    let want : Std.HashSet (Nat × String × Nat) := l.edges.foldl (·.insert ·) {}
    let only := edges.toList.filter (!want.contains ·)
    let missing := want.toList.filter (!edges.contains ·)
    if !only.isEmpty || !missing.isEmpty then
      wrong := wrong ++ [s!"edges: {edges.size} by Model.succ, {want.size} of the builder; only Lean's {only.take 3}, only the builder's {missing.take 3}"]
    let reached := seen.toList
    let violated := ((M.rules ++ M.keyRules).filter fun ρ =>
      reached.any fun s => !M.ruleHolds s ρ.body).map (·.name)
    let afters := (reached.flatMap (M.afterBroken β.intMax)).eraseDups
    let a := (violated ++ afters).mergeSort (· ≤ ·)
    let b := l.violated.mergeSort (· ≤ ·)
    if a != b then
      wrong := wrong ++ [s!"violated: {a} by Model.ruleHolds and Model.afterHolds, {b} of the builder"]
  return wrong

def main (args : List String) : IO UInt32 := do
  let [path] := args | do
    IO.eprintln "usage: deep-check FILE"
    return 2
  let text ← IO.FS.readFile path
  let mut (n, states, edges, bad) := (0, 0, 0, 0)
  for raw in text.splitOn "\n" do
    if raw.isEmpty then continue
    let l ← match Json.parse raw >>= fromJson? (α := Line) with
      | .ok l => pure l
      | .error e => do
        IO.eprintln s!"deep-check: a line does not parse: {e}"
        return 1
    n := n + 1
    match check l with
    | [] =>
      states := states + l.states.length
      edges := edges + l.edges.length
    | ws =>
      bad := bad + 1
      IO.eprintln s!"differs: {l.name}: {ws}"
  IO.println s!"deep-check: {n} models, {states} states, {edges} edges; {bad} differ"
  return if bad == 0 && n > 0 then 0 else 1
