/-!
# A certificate of the slot syntax and its Boolean check

One built system's actions in the slot syntax of `SymActions.lean`, over numbers: classes,
entities, columns, owners and actions by their position in the lists below. The terms,
predicates, effects and roles are `SymActions.lean`'s `Term`, `Pred`, `Eff` and
`Actions.lean`'s `Role` with every entity, column and owner a number (`RTerm`, `RPred`,
`REff`, `RRole`).

- per class: its slot count `n` and whether the group lets it move (`moves`,
  `Group::of`'s `Class::moves`);
- per entity: its class (`Group::class_of`) and whether it is pre-existing (`pre`);
- per column (every var of a row that is not its existence: `Column`, `Prop`, `Run`,
  `Raised`): its entity (`cent`) and its base (`cbase`);
- per owner: its child, its parent, whether it is optional, its base (`none` for `null`)
  and its start;
- per action: its parameters (an entity and a role each), its guards and its effects;
- `outside`: what the dump met that the syntax has no form for. A certificate with one is
  rejected;
- C17's part (`checkGroup`): the state's layout, samples of `Group::apply`, and the
  predicates outside guards (`checks`). `SymCheck.lean` says what accepting them means.

The Rust test `dump_syntax_certificates` writes one certificate per built system, and the
executable `syntax-check` (`SyntaxCheckMain.lean`) runs `check` on each.
`SyntaxCheck.lean::check_sound` proves that every system that fits a certificate `check`
accepts satisfies `WF`, `Built` and `Hyp`. This file imports nothing, so the executable
compiles it alone.
-/

namespace RdraIsh.SCert

/-- `Ref`: a parameter, a parameter in the successor, a quantifier (innermost first). -/
inductive RRef where
  | param (p : Nat)
  | next (p : Nat)
  | bound (i : Nat)
  deriving DecidableEq

/-- `Term`, over numbers. -/
inductive RTerm where
  | col (c : Nat) (r : RRef)
  | own (o : Nat) (r : RRef)
  | index (e : Nat) (r : RRef)
  | lit (v : Nat)
  | null
  | now
  deriving DecidableEq

/-- `Op`. -/
inductive ROp where
  | eq
  | ne
  | lt
  | le
  deriving DecidableEq

/-- `Pred`, over numbers. -/
inductive RPred where
  | tt
  | ff
  | cmp (x : RTerm) (op : ROp) (y : RTerm)
  | inn (x : RTerm) (ys : List RTerm)
  | not (p : RPred)
  | and (p q : RPred)
  | or (p q : RPred)
  | all (e : Nat) (p : RPred)
  | any (e : Nat) (p : RPred)
  | count (e : Nat) (p : RPred) (op : ROp) (m : Nat)

/-- `Eff`, over numbers. -/
inductive REff where
  | create (p : Nat)
  | delete (p : Nat)
  | setCol (c : Nat) (p : Nat) (v : Nat)
  | copyCol (c : Nat) (p q : Nat)
  | setOwn (o : Nat) (p q : Nat)
  | setOwnLit (o : Nat) (p : Nat) (v : Option Nat)
  | chooseCol (c : Nat) (p : Nat) (vs : List Nat)
  | chooseOwn (o : Nat) (p : Nat) (vs : List (Option Nat))
  | trans (c : Nat) (p : Nat) (arms : List (Nat × Nat))
  | tick
  deriving DecidableEq

/-- `Role`. -/
inductive RRole where
  | existing
  | parent
  | triggered
  | new
  | earlier (step : Nat)
  deriving DecidableEq

/-- `Start`. -/
inductive RStart where
  | base
  | any
  | identity
  deriving DecidableEq

/-- `=` or `≠`. -/
def ROp.eqNe : ROp → Bool
  | .eq => true
  | .ne => true
  | _ => false

/-- A certificate. -/
structure Data where
  n : List Nat
  moves : List Bool
  cls : List Nat
  pre : List Bool
  cent : List Nat
  cbase : List Nat
  child : List Nat
  par : List Nat
  opt : List Bool
  obase : List (Option Nat)
  ostart : List RStart
  params : List (List (Nat × RRole))
  guards : List (List RPred)
  effs : List (List REff)
  outside : List String
  /-- Where each entity's existence, each column and each owner starts in the state's bytes
  (`TransitionSystem::offset`), the bytes of no entity (the clock), and the state's length. -/
  exoff : List Nat := []
  coff : List Nat := []
  ooff : List Nat := []
  free : List Nat := []
  len : Nat := 0
  /-- `Group::apply` on a few states: each a permutation (every class's slots, class by
  class), a state and the image the code computed. -/
  samples : List (List Nat × List Nat × List Nat) := []
  /-- The predicates outside guards (invariants and their premises, `after` assertions,
  property and `can_reach` predicates), each with its rows as parameters. -/
  checks : List (List Nat × RPred) := []

namespace Data

variable (d : Data)

def nOf (k : Nat) : Nat := d.n.getD k 0
def movesOf (k : Nat) : Bool := d.moves.getD k false
def clsOf (e : Nat) : Nat := d.cls.getD e 0
def preOf (e : Nat) : Bool := d.pre.getD e false
def centOf (c : Nat) : Nat := d.cent.getD c 0
def cbaseOf (c : Nat) : Nat := d.cbase.getD c 0
/-- An owner past the last has a child past the last entity, which no parameter names. -/
def childOf (o : Nat) : Nat := d.child.getD o d.cls.length
def parOf (o : Nat) : Nat := d.par.getD o 0
def optOf (o : Nat) : Bool := d.opt.getD o false
def obaseOf (o : Nat) : Option Nat := d.obase.getD o none
/-- An owner past the last starts as `any`, which (G3) does not constrain. -/
def ostartOf (o : Nat) : RStart := d.ostart.getD o .any
def paramsOf (a : Nat) : List (Nat × RRole) := d.params.getD a []
def guardsOf (a : Nat) : List RPred := d.guards.getD a []
def effsOf (a : Nat) : List REff := d.effs.getD a []

/-! ## `WF` -/

/-- The entity of a parameter. -/
def pent (ps : List (Nat × RRole)) (p : Nat) : Option Nat := (ps[p]?).map Prod.fst

/-- The entity of the row a reference names (`refEnt`). -/
def refEnt (ps : List (Nat × RRole)) (ctx : List Nat) : RRef → Option Nat
  | .param p => pent ps p
  | .next p => pent ps p
  | .bound i => ctx[i]?

/-- `twf`. -/
def twf (ps : List (Nat × RRole)) (ctx : List Nat) : RTerm → Bool
  | .col c r => refEnt ps ctx r == some (d.centOf c)
  | .own o r => refEnt ps ctx r == some (d.childOf o)
  | .index e r => refEnt ps ctx r == some e
  | _ => true

/-- `pwf`. -/
def pwf (ps : List (Nat × RRole)) : List Nat → RPred → Bool
  | ctx, .cmp x _ y => d.twf ps ctx x && d.twf ps ctx y
  | ctx, .inn x ys => d.twf ps ctx x && ys.all (d.twf ps ctx)
  | ctx, .not p => pwf ps ctx p
  | ctx, .and p q => pwf ps ctx p && pwf ps ctx q
  | ctx, .or p q => pwf ps ctx p && pwf ps ctx q
  | ctx, .all e p => pwf ps (e :: ctx) p
  | ctx, .any e p => pwf ps (e :: ctx) p
  | ctx, .count e p _ _ => pwf ps (e :: ctx) p
  | _, .tt => true
  | _, .ff => true

/-- `ewf`. -/
def ewf (ps : List (Nat × RRole)) : REff → Bool
  | .create p => (pent ps p).isSome
  | .delete p => (pent ps p).isSome
  | .setCol c p _ => pent ps p == some (d.centOf c)
  | .copyCol c p _ => pent ps p == some (d.centOf c)
  | .chooseCol c p _ => pent ps p == some (d.centOf c)
  | .trans c p _ => pent ps p == some (d.centOf c)
  | .setOwn o p _ => pent ps p == some (d.childOf o)
  | .setOwnLit o p _ => pent ps p == some (d.childOf o)
  | .chooseOwn o p _ => pent ps p == some (d.childOf o)
  | .tick => true

/-- `WF.guards`. -/
def checkWfGuards : Bool :=
  (List.range d.guards.length).all fun a => (d.guardsOf a).all (d.pwf (d.paramsOf a) [])

/-- `WF.effs`. -/
def checkWfEffs : Bool :=
  (List.range d.effs.length).all fun a => (d.effsOf a).all (d.ewf (d.paramsOf a))

/-! ## `Built` -/

/-- `Built.new_create`: a `New` parameter has its create. -/
def checkNewCreate : Bool :=
  (List.range d.params.length).all fun a =>
    (List.range (d.paramsOf a).length).all fun p =>
      match (d.paramsOf a)[p]? with
      | some (_, .new) => (d.effsOf a).contains (.create p)
      | _ => true

/-- A run-mark conjunct `m = k` on the row of parameter `p` of entity `e`, `k` not `m`'s
base. -/
def isMark (e p : Nat) : RPred → Bool
  | .cmp (.col m (.param p')) .eq (.lit k) => p' == p && d.centOf m == e && d.cbaseOf m != k
  | _ => false

/-- `Built.earlier_mark`: an `Earlier` parameter has its run-mark conjunct. -/
def checkEarlierMark : Bool :=
  (List.range d.params.length).all fun a =>
    (List.range (d.paramsOf a).length).all fun p =>
      match (d.paramsOf a)[p]? with
      | some (e, .earlier _) => (d.guardsOf a).any (d.isMark e p)
      | _ => true

/-! ## `Hyp` -/

/-- `tcls`. -/
def tcls : RTerm → Option Nat
  | .own o _ => some (d.clsOf (d.parOf o))
  | .index e _ => some (d.clsOf e)
  | _ => none

/-- `ecl`. -/
def ecl (x : RTerm) : Option Nat :=
  match d.tcls x with
  | some k => if d.movesOf k then some k else none
  | none => none

/-- `g1cmp`. -/
def g1cmp (x : RTerm) (op : ROp) (y : RTerm) : Bool :=
  (d.ecl x == d.ecl y && ((d.ecl x).isNone || op.eqNe)) ||
    (op.eqNe && (x == .null || y == .null))

/-- `G1`. -/
def g1 : RPred → Bool
  | .cmp x op y => d.g1cmp x op y
  | .inn x ys => (d.ecl x).isNone && ys.all fun y => (d.ecl y).isNone
  | .not p => g1 p
  | .and p q => g1 p && g1 q
  | .or p q => g1 p && g1 q
  | .all _ p => g1 p
  | .any _ p => g1 p
  | .count _ p _ _ => g1 p
  | .tt => true
  | .ff => true

/-- `g6t`. -/
def g6t (ps : List (Nat × RRole)) : RTerm → Bool
  | .own _ (.param p) => (ps[p]?).all fun q => q.2 != .new
  | _ => true

/-- `G6`. -/
def g6 (ps : List (Nat × RRole)) : RPred → Bool
  | .cmp x _ y => g6t ps x && g6t ps y
  | .inn x ys => g6t ps x && ys.all (g6t ps)
  | .not p => g6 ps p
  | .and p q => g6 ps p && g6 ps q
  | .or p q => g6 ps p && g6 ps q
  | .all _ p => g6 ps p
  | .any _ p => g6 ps p
  | .count _ p _ _ => g6 ps p
  | .tt => true
  | .ff => true

/-- The class of an owner's parent, and whether it moves. -/
def pcls (o : Nat) : Nat := d.clsOf (d.parOf o)

/-- `G2`. -/
def g2 (ps : List (Nat × RRole)) : REff → Bool
  | .setOwn o _ q => match ps[q]? with
    | some q' => d.clsOf q'.1 == d.pcls o ||
        (!d.movesOf (d.pcls o) && !d.movesOf (d.clsOf q'.1))
    | none => false
  | .setOwnLit o _ v => v.isNone || !d.movesOf (d.pcls o)
  | .copyCol _ _ q => match ps[q]? with
    | some q' => !d.movesOf (d.clsOf q'.1)
    | none => false
  | .chooseOwn o _ vs => (List.range (d.nOf (d.pcls o))).all (fun k => vs.contains (some k)) ||
      !d.movesOf (d.pcls o)
  | _ => true

/-- `G3` for one owner. -/
def g3 (o : Nat) : Bool :=
  (d.ostartOf o != .identity || d.clsOf (d.childOf o) == d.pcls o ||
      (!d.movesOf (d.clsOf (d.childOf o)) && !d.movesOf (d.pcls o))) &&
    (d.ostartOf o != .base || !d.preOf (d.childOf o) || (d.optOf o && d.obaseOf o == none) ||
      !d.movesOf (d.pcls o))

/-- An effect that writes owner `o` of parameter `p`'s row from a parameter or a choice. -/
def writesOwn (o p : Nat) : REff → Bool
  | .setOwn o' p' _ => o' == o && p' == p
  | .chooseOwn o' p' _ => o' == o && p' == p
  | _ => false

/-- `G4` for one action. -/
def g4 (a : Nat) : Bool :=
  (d.effsOf a).all fun x => match x with
    | .create p => (List.range d.child.length).all fun o =>
        pent (d.paramsOf a) p != some (d.childOf o) || (d.optOf o && d.obaseOf o == none) ||
          !d.movesOf (d.pcls o) || (d.effsOf a).any (writesOwn o p)
    | _ => true

def checkG1 : Bool := (List.range d.guards.length).all fun a => (d.guardsOf a).all d.g1
def checkG2 : Bool :=
  (List.range d.effs.length).all fun a => (d.effsOf a).all (d.g2 (d.paramsOf a))
def checkG3 : Bool := (List.range d.ostart.length).all d.g3
def checkG4 : Bool := (List.range d.effs.length).all d.g4
def checkG6 : Bool :=
  (List.range d.guards.length).all fun a => (d.guardsOf a).all (g6 (d.paramsOf a))

/-! ## The check -/

/-- One entry per class, entity, column, owner and action in each list, every class and
entity named in range, and nothing outside the syntax. -/
def wellFormed : Bool :=
  d.moves.length == d.n.length && d.pre.length == d.cls.length &&
    d.cbase.length == d.cent.length && d.par.length == d.child.length &&
    d.opt.length == d.child.length && d.obase.length == d.child.length &&
    d.ostart.length == d.child.length && d.guards.length == d.params.length &&
    d.effs.length == d.params.length && d.cls.all (· < d.n.length) &&
    (d.cent ++ d.child ++ d.par).all (· < d.cls.length) &&
    d.params.all (fun ps => ps.all fun q => q.1 < d.cls.length)

/-- The check of a certificate. -/
def check : Bool :=
  d.wellFormed && d.outside.isEmpty && d.checkWfGuards && d.checkWfEffs && d.checkNewCreate &&
    d.checkEarlierMark && d.checkG1 && d.checkG2 && d.checkG3 && d.checkG4 && d.checkG6

/-! ## The predicates outside guards -/

/-- A check's rows as parameters: each is bound where the evaluator reads it (present, or
present or deleted), as an `Existing` parameter is. -/
def checkPs (ps : List Nat) : List (Nat × RRole) := ps.map fun e => (e, .existing)

/-- Every check is well typed (and meets `G6`, which holds of `Existing` parameters). -/
def checkChecksWf : Bool :=
  d.checks.all fun (ps, φ) => d.pwf (checkPs ps) [] φ && g6 (checkPs ps) φ

/-- Every check meets `G1`. -/
def checkChecksG1 : Bool := d.checks.all fun (_, φ) => d.g1 φ

/-! ## `Group::apply` against `act` -/

def exoffOf (e : Nat) : Nat := d.exoff.getD e 0
def coffOf (c : Nat) : Nat := d.coff.getD c 0
def ooffOf (o : Nat) : Nat := d.ooff.getD o 0

/-- Where class `κ`'s slots start in a permutation (`Class::first`). -/
def firstOf (κ : Nat) : Nat := (d.n.take κ).foldl (· + ·) 0

/-- Where `perm` takes slot `k` of class `κ`; past the class's slots, `k`. -/
def fR (perm : Array Nat) (κ k : Nat) : Nat :=
  if k < d.nOf κ then perm.getD (d.firstOf κ + k) k else k

/-- `rel` on an owner's byte: `0` is `null` when the owner is optional, and slot `k` is
`k + 1` there. -/
def relB (perm : Array Nat) (o v : Nat) : Nat :=
  if d.optOf o then (if v == 0 then 0 else d.fR perm (d.pcls o) (v - 1) + 1)
  else d.fR perm (d.pcls o) v

/-- `act`, byte by byte: slot `k` of each existence, column and owner goes to `perm`'s image
of `k` in its class, an owner on a row that is not absent relabelled; the clock stays. -/
def actOk (perm s out : Array Nat) : Bool :=
  ((List.range d.cls.length).all fun e => (List.range (d.nOf (d.clsOf e))).all fun k =>
    out.getD (d.exoffOf e + d.fR perm (d.clsOf e) k) 0 == s.getD (d.exoffOf e + k) 0) &&
  ((List.range d.cent.length).all fun c =>
    (List.range (d.nOf (d.clsOf (d.centOf c)))).all fun k =>
      out.getD (d.coffOf c + d.fR perm (d.clsOf (d.centOf c)) k) 0 ==
        s.getD (d.coffOf c + k) 0) &&
  ((List.range d.child.length).all fun o =>
    (List.range (d.nOf (d.clsOf (d.childOf o)))).all fun k =>
      out.getD (d.ooffOf o + d.fR perm (d.clsOf (d.childOf o)) k) 0 ==
        (if s.getD (d.exoffOf (d.childOf o) + k) 0 == 0 then s.getD (d.ooffOf o + k) 0
        else d.relB perm o (s.getD (d.ooffOf o + k) 0))) &&
  d.free.all fun i => out.getD i 0 == s.getD i 0

/-- `perm` permutes the slots of each class. -/
def permOk (perm : Array Nat) : Bool :=
  perm.size == d.n.foldl (· + ·) 0 &&
    (List.range d.n.length).all fun κ =>
      ((List.range (d.nOf κ)).map (d.fR perm κ)).mergeSort == List.range (d.nOf κ)

/-- The offsets cover each byte of the state once. -/
def layoutOk : Bool :=
  d.exoff.length == d.cls.length && d.coff.length == d.cent.length &&
    d.ooff.length == d.child.length &&
    ((List.range d.cls.length).flatMap (fun e =>
        (List.range (d.nOf (d.clsOf e))).map (d.exoffOf e + ·)) ++
      (List.range d.cent.length).flatMap (fun c =>
        (List.range (d.nOf (d.clsOf (d.centOf c)))).map (d.coffOf c + ·)) ++
      (List.range d.child.length).flatMap (fun o =>
        (List.range (d.nOf (d.clsOf (d.childOf o)))).map (d.ooffOf o + ·)) ++
      d.free).mergeSort == List.range d.len

/-- Every sample's image is `act` of its state under its permutation. -/
def checkAct : Bool :=
  !d.samples.isEmpty && d.samples.all fun (p, s, out) =>
    d.permOk p.toArray && s.length == d.len && out.length == d.len &&
      d.actOk p.toArray s.toArray out.toArray

/-- The checks C17 adds to `check`. -/
def checkGroup : Bool :=
  d.layoutOk && d.checkAct && d.checkChecksWf && d.checkChecksG1

/-- The parts `check` fails, by name, for the executable's report. -/
def failures : List String :=
  [("well-formed", d.wellFormed), ("syntax", d.outside.isEmpty),
    ("WF.guards", d.checkWfGuards), ("WF.effs", d.checkWfEffs),
    ("Built.new_create", d.checkNewCreate), ("Built.earlier_mark", d.checkEarlierMark),
    ("Hyp.g1", d.checkG1), ("Hyp.g2", d.checkG2), ("Hyp.g3", d.checkG3),
    ("Hyp.g4", d.checkG4), ("Hyp.g6", d.checkG6), ("layout", d.layoutOk),
    ("act", d.checkAct), ("checks.wf", d.checkChecksWf),
    ("checks.g1", d.checkChecksG1)].filterMap fun (n, ok) =>
      if ok then none else some n

end Data

end RdraIsh.SCert
