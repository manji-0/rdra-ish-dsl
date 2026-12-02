import Lean.Data.Json
import Std.Data.HashMap
import Std.Data.HashSet
import RdraIsh.Deep.Json
import RdraIsh.Deep.Built
import RdraIsh.Deep.Local
import RdraIsh.Deep.Local1
import RdraIsh.Deep.Local2
import RdraIsh.Deep.Local3
import RdraIsh.Deep.LocalS

/-! `lake exe deep-compile-check FILE`: per line of FILE, as the Rust test `dump_deep_models`
writes it, the built system (`ts`, `Deep/Built.lean`) explored by the Lean model of the
explorer's step (`TS.inits`, `TS.succ`) must reach as many states and labelled edges as the
builder's own run did. This holds the model of the step, the link `Deep/Built.lean` assumes,
to the explorer on every dumped system. -/

open Lean RdraIsh

instance : Hashable Built.State := inferInstanceAs (Hashable (List (List Nat)))

structure Line where
  name : String
  slots : List Nat
  intMax : Nat
  model : Deep.Model
  states : List Deep.State
  edges : List (Nat × String × Nat)
  ts : Built.TS
  /-- A guard of the model reads an `.along(…)` path, which the dump writes as a read of the
  parent or a child; the builder reads it as a witness the key links, a compilation the local
  checks do not restate, so the line is outside them. -/
  along : Option Bool := none
  deriving FromJson

/-- The states and distinct labelled edges a search of `T` reaches, or `none` past `cap`. -/
def explore (T : Built.TS) (cap : Nat) : Option (Nat × Nat) := Id.run do
  let mut ids : Std.HashMap Built.State Nat := {}
  let mut queue : Array Built.State := #[]
  for s in T.inits do
    if !ids.contains s then
      ids := ids.insert s ids.size
      queue := queue.push s
  let mut edges : Std.HashSet (Nat × Nat × Nat) := {}
  let mut pos := 0
  while pos < queue.size do
    if ids.size > cap then return none
    let s := queue[pos]!
    let f := ids.getD s 0
    pos := pos + 1
    for (a, t) in T.succ s do
      let to ← match ids.get? t with
        | some i => pure i
        | none => do
          let i := ids.size
          ids := ids.insert t i
          queue := queue.push t
          pure i
      edges := edges.insert (f, a, to)
  return some (ids.size, edges.size)

def main (args : List String) : IO UInt32 := do
  let [path] := args | do
    IO.eprintln "usage: deep-compile-check FILE"
    return 2
  let text ← IO.FS.readFile path
  let mut (n, bad, skipped, local_, outside) := (0, 0, 0, 0, 0)
  let mut local1 := 0
  let mut local2 := 0
  let mut local3 := 0
  let mut localS := 0
  let mut along := 0
  for raw in text.splitOn "\n" do
    if raw.isEmpty then continue
    let l ← match Json.parse raw >>= fromJson? (α := Line) with
      | .ok l => pure l
      | .error e => do
        IO.eprintln s!"deep-compile-check: a line does not parse: {e}"
        return 1
    n := n + 1
    if l.ts.clock then
      skipped := skipped + 1
      continue
    let β : Deep.Bounds := { slots := fun i => l.slots.getD i 0, intMax := l.intMax }
    if l.along == some true then
      along := along + 1
    else if l.model.core0 then
      if Deep.check l.model l.ts β then
        local_ := local_ + 1
      else
        bad := bad + 1
        IO.eprintln s!"differs: {l.name}: the local check of Core₀ fails: {Deep.checkWhy l.model l.ts β}"
    else if l.model.core1 then
      if Deep.check1 l.model l.ts β then
        local1 := local1 + 1
      else
        bad := bad + 1
        IO.eprintln s!"differs: {l.name}: the local check of Core₁ fails: {Deep.check1Why l.model l.ts β}"
    else if l.model.core2a then
      if Deep.check2 l.model l.ts β then
        local2 := local2 + 1
      else
        bad := bad + 1
        IO.eprintln s!"differs: {l.name}: the local check of Core₂ₐ fails: {Deep.check2Why l.model l.ts β}"
    else if l.model.core3a then
      if Deep.check3 l.model l.ts β then
        local3 := local3 + 1
      else
        bad := bad + 1
        IO.eprintln s!"differs: {l.name}: the local check of Core₃ₐ fails: {Deep.check3Why l.model l.ts β}"
    else if l.model.coreS then
      if Deep.checkS l.model l.ts β then
        localS := localS + 1
      else
        bad := bad + 1
        IO.eprintln s!"differs: {l.name}: the local check of Coreₛ fails: {Deep.checkSWhy l.model l.ts β}"
    else
      outside := outside + 1
    let want := (l.states.length, l.edges.length)
    match explore l.ts (want.1 + 1) with
    | none =>
      bad := bad + 1
      IO.eprintln s!"differs: {l.name}: the model of the step reaches more than {want.1} states"
    | some got =>
      if got != want then
        bad := bad + 1
        IO.eprintln s!"differs: {l.name}: {got.1} states and {got.2} edges by the model of the step, {want.1} and {want.2} of the builder"
  IO.println s!"deep-compile-check: {n} systems, {skipped} with a clock skipped; {local_} pass the local check of Core₀, {local1} that of Core₁, {local2} that of Core₂ₐ, {local3} that of Core₃ₐ, {localS} that of Coreₛ, {outside} outside all five, {along} with an .along guard outside them; {bad} differ"
  return if bad == 0 && n > 0 then 0 else 1
