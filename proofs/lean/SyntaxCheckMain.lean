import Lean.Data.Json
import RdraIsh.SyntaxCert

/-! `lake exe syntax-check FILE`: run `RdraIsh.SCert.Data.check` on every certificate of
FILE, one JSON object per line, as the Rust test `dump_syntax_certificates` writes them
(`build/syntax_dump.rs::syntax_certificate`). `SyntaxCheck.lean::check_sound` is what an accepted
certificate means. It exits 0 when every certificate is accepted and there is at least one,
and names each rejected one with the parts it fails.

The encoding: a reference is `["p", p]`, `["n", p]` or `["b", i]`; a term `["col", c, ref]`,
`["own", o, ref]`, `["index", e, ref]`, `["lit", v]`, `["null"]` or `["now"]`; an operator
`"eq"`, `"ne"`, `"lt"` or `"le"`; a predicate `["tt"]`, `["ff"]`, `["cmp", x, op, y]`,
`["in", x, [y, …]]`, `["not", p]`, `["and", p, q]`, `["or", p, q]`, `["all", e, p]`,
`["any", e, p]` or `["count", e, p, op, m]`; an effect `["create", p]`, `["delete", p]`,
`["setCol", c, p, v]`, `["copyCol", c, p, q]`, `["setOwn", o, p, q]`,
`["setOwnLit", o, p, v or null]`, `["chooseCol", c, p, [v, …]]`,
`["chooseOwn", o, p, [v or null, …]]`, `["trans", c, p, [[from, to], …]]` or `["tick"]`; a
role `"existing"`, `"parent"`, `"triggered"`, `"new"` or `["earlier", step]`; a start
`"base"`, `"any"` or `"identity"`. -/

open Lean RdraIsh.SCert

def arr (j : Json) : Except String (List Json) := return (← j.getArr?).toList

def parseRef (j : Json) : Except String RRef := do
  match ← arr j with
  | [t, n] =>
    let n ← n.getNat?
    match ← t.getStr? with
    | "p" => pure (.param n)
    | "n" => pure (.next n)
    | "b" => pure (.bound n)
    | s => throw s!"a reference {s}"
  | _ => throw s!"a reference {j}"

def parseTerm (j : Json) : Except String RTerm := do
  let l ← arr j
  let tag ← (l.headD Json.null).getStr?
  match tag, l.drop 1 with
  | "col", [c, r] => return .col (← c.getNat?) (← parseRef r)
  | "own", [o, r] => return .own (← o.getNat?) (← parseRef r)
  | "index", [e, r] => return .index (← e.getNat?) (← parseRef r)
  | "lit", [v] => return .lit (← v.getNat?)
  | "null", [] => return .null
  | "now", [] => return .now
  | _, _ => throw s!"a term {j}"

def parseOp (j : Json) : Except String ROp := do
  match ← j.getStr? with
  | "eq" => pure .eq
  | "ne" => pure .ne
  | "lt" => pure .lt
  | "le" => pure .le
  | s => throw s!"an operator {s}"

partial def parsePred (j : Json) : Except String RPred := do
  let l ← arr j
  let tag ← (l.headD Json.null).getStr?
  match tag, l.drop 1 with
  | "tt", [] => return .tt
  | "ff", [] => return .ff
  | "cmp", [x, op, y] => return .cmp (← parseTerm x) (← parseOp op) (← parseTerm y)
  | "in", [x, ys] => return .inn (← parseTerm x) (← (← arr ys).mapM parseTerm)
  | "not", [p] => return .not (← parsePred p)
  | "and", [p, q] => return .and (← parsePred p) (← parsePred q)
  | "or", [p, q] => return .or (← parsePred p) (← parsePred q)
  | "all", [e, p] => return .all (← e.getNat?) (← parsePred p)
  | "any", [e, p] => return .any (← e.getNat?) (← parsePred p)
  | "count", [e, p, op, m] =>
    return .count (← e.getNat?) (← parsePred p) (← parseOp op) (← m.getNat?)
  | _, _ => throw s!"a predicate {j}"

def optNat (j : Json) : Except String (Option Nat) :=
  if j.isNull then pure none else some <$> j.getNat?

def parseEff (j : Json) : Except String REff := do
  let l ← arr j
  let tag ← (l.headD Json.null).getStr?
  match tag, l.drop 1 with
  | "create", [p] => return .create (← p.getNat?)
  | "delete", [p] => return .delete (← p.getNat?)
  | "setCol", [c, p, v] => return .setCol (← c.getNat?) (← p.getNat?) (← v.getNat?)
  | "copyCol", [c, p, q] => return .copyCol (← c.getNat?) (← p.getNat?) (← q.getNat?)
  | "setOwn", [o, p, q] => return .setOwn (← o.getNat?) (← p.getNat?) (← q.getNat?)
  | "setOwnLit", [o, p, v] => return .setOwnLit (← o.getNat?) (← p.getNat?) (← optNat v)
  | "chooseCol", [c, p, vs] =>
    return .chooseCol (← c.getNat?) (← p.getNat?) (← (← arr vs).mapM (·.getNat?))
  | "chooseOwn", [o, p, vs] =>
    return .chooseOwn (← o.getNat?) (← p.getNat?) (← (← arr vs).mapM optNat)
  | "trans", [c, p, arms] =>
    let arms ← (← arr arms).mapM fun a => do
      match ← arr a with
      | [f, t] => return ((← f.getNat?), (← t.getNat?))
      | _ => throw s!"an arm {a}"
    return .trans (← c.getNat?) (← p.getNat?) arms
  | "tick", [] => return .tick
  | _, _ => throw s!"an effect {j}"

def parseRole (j : Json) : Except String RRole := do
  match j.getStr? with
  | .ok "existing" => pure .existing
  | .ok "parent" => pure .parent
  | .ok "triggered" => pure .triggered
  | .ok "new" => pure .new
  | _ =>
    match ← arr j with
    | [t, st] =>
      if (← t.getStr?) == "earlier" then return .earlier (← st.getNat?)
      throw s!"a role {j}"
    | _ => throw s!"a role {j}"

def parseStart (j : Json) : Except String RStart := do
  match ← j.getStr? with
  | "base" => pure .base
  | "any" => pure .any
  | "identity" => pure .identity
  | s => throw s!"a start {s}"

def parseCertificate (j : Json) : Except String Data := do
  let field (k : String) : Except String (List Json) := do arr (← j.getObjVal? k)
  let nats (k : String) : Except String (List Nat) := do (← field k).mapM (·.getNat?)
  let bools (k : String) : Except String (List Bool) := do (← field k).mapM (·.getBool?)
  let lists {α : Type} (k : String) (f : Json → Except String α) :
      Except String (List (List α)) := do
    (← field k).mapM fun l => do (← arr l).mapM f
  let param (q : Json) : Except String (Nat × RRole) := do
    match ← arr q with
    | [e, r] => return ((← e.getNat?), (← parseRole r))
    | _ => throw s!"a parameter {q}"
  let sample (x : Json) : Except String (List Nat × List Nat × List Nat) := do
    match ← arr x with
    | [p, s, out] =>
      let ns (y : Json) : Except String (List Nat) := do (← arr y).mapM (·.getNat?)
      return ((← ns p), (← ns s), (← ns out))
    | _ => throw s!"a sample {x}"
  let check (x : Json) : Except String (List Nat × RPred) := do
    match ← arr x with
    | [ps, φ] => return ((← (← arr ps).mapM (·.getNat?)), (← parsePred φ))
    | _ => throw s!"a check {x}"
  return {
    n := ← nats "n", moves := ← bools "moves", cls := ← nats "cls", pre := ← bools "pre",
    cent := ← nats "cent", cbase := ← nats "cbase", child := ← nats "child",
    par := ← nats "par", opt := ← bools "opt", obase := ← (← field "obase").mapM optNat,
    ostart := ← (← field "ostart").mapM parseStart, params := ← lists "params" param,
    guards := ← lists "guards" parsePred, effs := ← lists "effs" parseEff,
    outside := ← (← field "outside").mapM (·.getStr?),
    exoff := ← nats "exoff", coff := ← nats "coff", ooff := ← nats "ooff",
    free := ← nats "free", len := ← (← j.getObjVal? "len").getNat?,
    samples := ← (← field "samples").mapM sample,
    checks := ← (← field "checks").mapM check }

def main (args : List String) : IO UInt32 := do
  let [path] := args | IO.eprintln "usage: syntax-check FILE"; return 2
  let text ← IO.FS.readFile path
  let mut accepted := 0
  let mut rejected := 0
  let mut actions := 0
  let mut guards := 0
  let mut effects := 0
  for line in text.splitOn "\n" do
    if line.isEmpty then continue
    match Json.parse line with
    | .error e => IO.eprintln s!"syntax-check: unreadable line: {e}"; rejected := rejected + 1
    | .ok j =>
      let name := (j.getObjValAs? String "name").toOption.getD "?"
      match parseCertificate j with
      | .error e => IO.eprintln s!"syntax-check: {name}: {e}"; rejected := rejected + 1
      | .ok d =>
        actions := actions + d.params.length
        guards := guards + (d.guards.map List.length).sum
        effects := effects + (d.effs.map List.length).sum
        if d.check && d.checkGroup then accepted := accepted + 1
        else
          IO.eprintln s!"syntax-check: {name}: rejected: {d.failures}"
          rejected := rejected + 1
  IO.println s!"syntax-check: {accepted} certificates accepted ({actions} actions, {guards} guards, {effects} effects), {rejected} rejected"
  return if rejected == 0 && accepted > 0 then 0 else 1
