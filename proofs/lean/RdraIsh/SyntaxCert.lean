/-!
# A certificate of the slot syntax and its Boolean check

One built system's actions in the slot syntax of `SymActions.lean`, over numbers: classes,
entities, columns, owners and actions by their position in the lists below. The terms,
predicates, effects and roles are `SymActions.lean`'s `Term`, `Pred`, `Eff` and
`Actions.lean`'s `Role` with every entity, column and owner a number (`RTerm`, `RPred`,
`REff`, `RRole`).

- per class: its slot count `n`;
- per entity: its class and whether it is pre-existing (`pre`);
- per column (every var of a row that is not its existence: `Column`, `Prop`, `Run`,
  `Raised`): its entity (`cent`) and its base (`cbase`);
- per owner: its child, its parent, whether it is optional, its base (`none` for `null`)
  and its start;
- per action: its parameters (an entity and a role each), its guards and its effects;
- `outside`: what the dump met that the syntax has no form for. A certificate with one is
  rejected.

The Rust test `dump_syntax_certificates` writes one certificate per built system, and the
executable `syntax-check` (`SyntaxCheckMain.lean`) runs `check` on each.
`SyntaxCheck.lean::check_sound` proves that every system that fits a certificate `check`
accepts satisfies `WF` and `Built`. This file imports nothing, so the executable compiles it
alone.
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

/-- `Pred`, over numbers. `calc` and `total` name what the comparison reads and not its functions: the
check needs none of them. -/
inductive RPred where
  | tt
  | ff
  | cmp (x : RTerm) (op : ROp) (y : RTerm)
  | inn (x : RTerm) (ys : List RTerm)
  | calc (xs : List RTerm)
  | not (p : RPred)
  | and (p q : RPred)
  | or (p q : RPred)
  | all (e : Nat) (p : RPred)
  | any (e : Nat) (p : RPred)
  | count (e : Nat) (p : RPred) (op : ROp) (m : Nat)
  | total (e : Nat) (p q : RPred) (xs ys : List RTerm)
  deriving DecidableEq

/-- `Eff`, over numbers. `each` leaves out how the new value follows from the old one and the
amounts: the check needs none of it. -/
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
  | each (c : Nat) (e : Nat) (m : RPred) (amt : Nat)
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

/-- A certificate. -/
structure Data where
  n : List Nat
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

namespace Data

variable (d : Data)

def nOf (k : Nat) : Nat := d.n.getD k 0
def clsOf (e : Nat) : Nat := d.cls.getD e 0
def preOf (e : Nat) : Bool := d.pre.getD e false
def centOf (c : Nat) : Nat := d.cent.getD c 0
def cbaseOf (c : Nat) : Nat := d.cbase.getD c 0
/-- An owner past the last has a child past the last entity, which no parameter names. -/
def childOf (o : Nat) : Nat := d.child.getD o d.cls.length
def parOf (o : Nat) : Nat := d.par.getD o 0
def optOf (o : Nat) : Bool := d.opt.getD o false
def obaseOf (o : Nat) : Option Nat := d.obase.getD o none
/-- An owner past the last starts as `any`. -/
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
  | ctx, .calc xs => xs.all (d.twf ps ctx)
  | ctx, .not p => pwf ps ctx p
  | ctx, .and p q => pwf ps ctx p && pwf ps ctx q
  | ctx, .or p q => pwf ps ctx p && pwf ps ctx q
  | ctx, .all e p => pwf ps (e :: ctx) p
  | ctx, .any e p => pwf ps (e :: ctx) p
  | ctx, .count e p _ _ => pwf ps (e :: ctx) p
  | ctx, .total e p q xs ys => pwf ps (e :: ctx) p && (pwf ps (e :: ctx) q &&
      (xs.all (d.twf ps (e :: ctx)) && ys.all (d.twf ps ctx)))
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
  | .each c e m amt => d.pwf ps [d.centOf c, e] m && d.centOf amt == e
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

/-- `refNext`. -/
def refNext : RRef → Bool
  | .next _ => true
  | _ => false

/-- `termNext`. -/
def termNext : RTerm → Bool
  | .col _ r => refNext r
  | .own _ r => refNext r
  | .index _ r => refNext r
  | _ => false

/-- `predNext`. -/
def predNext : RPred → Bool
  | .cmp x _ y => termNext x || termNext y
  | .inn x ys => termNext x || ys.any termNext
  | .calc xs => xs.any termNext
  | .not p => predNext p
  | .and p q => predNext p || predNext q
  | .or p q => predNext p || predNext q
  | .all _ p => predNext p
  | .any _ p => predNext p
  | .count _ p _ _ => predNext p
  | .total _ p q xs ys => predNext p || (predNext q || (xs.any termNext || ys.any termNext))
  | .tt => false
  | .ff => false

/-- Whether a term reads the column `c`. -/
def termCol (c : Nat) : RTerm → Bool
  | .col c' _ => c' == c
  | _ => false

/-- Whether a predicate reads the column `c`. -/
def predCol (c : Nat) : RPred → Bool
  | .cmp x _ y => termCol c x || termCol c y
  | .inn x ys => termCol c x || ys.any (termCol c)
  | .calc xs => xs.any (termCol c)
  | .not p => predCol c p
  | .and p q => predCol c p || predCol c q
  | .or p q => predCol c p || predCol c q
  | .all _ p => predCol c p
  | .any _ p => predCol c p
  | .count _ p _ _ => predCol c p
  | .total _ p q xs ys =>
    predCol c p || (predCol c q || (xs.any (termCol c) || ys.any (termCol c)))
  | .tt => false
  | .ff => false

/-- `Built.each_next`: no guard on the successor reads a column that a step on every matching
row writes. -/
def checkEachNext : Bool :=
  (List.range d.effs.length).all fun a => (d.effsOf a).all fun x => match x with
    | .each c _ _ _ => (d.guardsOf a).all fun φ => !(predNext φ && predCol c φ)
    | _ => true

/-! ## The check -/

/-- One entry per class, entity, column, owner and action in each list, every class and
entity named in range, and nothing outside the syntax. -/
def wellFormed : Bool :=
  d.pre.length == d.cls.length &&
    d.cbase.length == d.cent.length && d.par.length == d.child.length &&
    d.opt.length == d.child.length && d.obase.length == d.child.length &&
    d.ostart.length == d.child.length && d.guards.length == d.params.length &&
    d.effs.length == d.params.length && d.cls.all (· < d.n.length) &&
    (d.cent ++ d.child ++ d.par).all (· < d.cls.length) &&
    d.params.all (fun ps => ps.all fun q => q.1 < d.cls.length)

/-- The check of a certificate. -/
def check : Bool :=
  d.wellFormed && d.outside.isEmpty && d.checkWfGuards && d.checkWfEffs && d.checkNewCreate &&
    d.checkEarlierMark && d.checkEachNext

/-- The parts `check` fails, by name, for the executable's report. -/
def failures : List String :=
  [("well-formed", d.wellFormed), ("syntax", d.outside.isEmpty),
    ("WF.guards", d.checkWfGuards), ("WF.effs", d.checkWfEffs),
    ("Built.new_create", d.checkNewCreate),
    ("Built.earlier_mark", d.checkEarlierMark), ("Built.each_next", d.checkEachNext)].filterMap fun (n, ok) =>
      if ok then none else some n

end Data

end RdraIsh.SCert
