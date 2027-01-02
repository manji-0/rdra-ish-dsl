import RdraIsh.LTS
import RdraIsh.Actions

/-!
# The slot model of a cone system

The actions of a cone system as syntax over slots, and the transition system that syntax
defines (`Sys.lts`):

- entities `E` in classes `K` (`cls`); every entity of a class has the class's `n κ` slots;
- a state gives each slot an existence (`Ex`), each data column `C` and each owner `O` a
  value per slot, and the clock. An owner's value is `some k`, the parent's slot `k`, or
  `none` (`null`); the code's optional encoding `k + 1` is not modelled;
- terms, predicates and effects follow `lifecycle/types.rs` (`Term`, `Pred`, `Effect`):
  a term reads a column or an owner at a parameter (`At::Param`), at a parameter's slot in
  the successor (`At::Next`) or at a quantifier's slot (`At::Bound`), names a row
  (`Term::Index`), or is a literal, `null` or the clock; quantifiers range over the present
  slots of the pre-state (`expr.rs`). Effects are read pointwise: a location takes the value
  of the last effect in the list that writes it, and its old value when none does;
- a step binds each parameter by its role (`candidate_slots`): `Existing`, `Parent` and
  `Triggered` a present slot, `New` the lowest absent slot, `Earlier` any slot; every choice
  effect picks a value (`Binding.choice`, by the effect's position). Parameters, roles and
  bindings are those of `Actions.lean`, and a role binds what `Rows.cand` says, through
  `rows` on a slot's existence (`roleOk`).

Two conditions on the syntax are structures:

- `WF`: the terms and effects are well typed (a column or owner is read and written on a row
  of its own entity, every parameter named exists).
- `Built`: what the builder gives. A `New` parameter is created by its action
  (`build/actions.rs`); an `Earlier` parameter carries a run-mark conjunct `mark = k` whose
  base is not `k` (`run_marks`); a guard on the successor reads no column an `each` writes. The `Earlier { step: 0 }` parameters of the extended
  sub-lifecycle (`reduce/extended.rs`) do not satisfy the second.

Simplifications against `each_successor`: the effects are read in list order (the code
applies the deletes after the other effects and the choices after the deletes, and drops a
choice on a deleted row); a `Transition` is a choice among its arms from the pre-state
value; owner `Transition`s are not in the syntax; `Domain` sizes of data columns are not
checked.
-/

namespace RdraIsh.SymAct

open LTS
open Act (Role Param Binding Rows)

/-- The existence of a slot (`Value::ABSENT`, `PRESENT`, `DELETED`). -/
inductive Ex where
  | absent
  | present
  | deleted
  deriving DecidableEq

/-- How a variable of a pre-existing row starts (`Start`). -/
inductive Start where
  | base
  | any
  | identity
  deriving DecidableEq

/-- Where a term reads (`At`). -/
inductive Ref where
  | param (p : Nat)
  | next (p : Nat)
  | bound (i : Nat)

/-- A term (`Term`). `index e r` is the slot of the row `r`, a row of `e`. -/
inductive Term (E C O : Type) where
  | col (c : C) (r : Ref)
  | own (o : O) (r : Ref)
  | index (e : E) (r : Ref)
  | lit (v : Nat)
  | null
  | now

/-- A comparison (`CmpOp`); `Gt` and `Ge` are `Lt` and `Le` with the operands swapped. -/
inductive Op where
  | eq
  | ne
  | lt
  | le

/-- A predicate (`Pred`), with binary `And` and `Or`. `calc f xs` is a comparison with
arithmetic in it (`Term::Arith`): some function `f` of what the arithmetic's operands `xs`,
and any other term compared, hold. No proof says which function.

`total e p q w xs f ys` is a total (`Pred::Total`): each present row of `e` is worth `w` of whether `p`
and `q` hold of it and of what `xs` hold there, and `f` compares the sum with what `ys` hold. The
one or two addends of the code are `p` and `q`. No proof says which functions `w` and `f` are. -/
inductive Pred (E C O : Type) where
  | tt
  | ff
  | cmp (x : Term E C O) (op : Op) (y : Term E C O)
  | inn (x : Term E C O) (ys : List (Term E C O))
  | calc (f : List (Option Nat) → Bool) (xs : List (Term E C O))
  | not (p : Pred E C O)
  | and (p q : Pred E C O)
  | or (p q : Pred E C O)
  | all (e : E) (p : Pred E C O)
  | any (e : E) (p : Pred E C O)
  | count (e : E) (p : Pred E C O) (op : Op) (m : Nat)
  | total (e : E) (p q : Pred E C O) (w : Bool → Bool → List (Option Nat) → Int)
      (xs : List (Term E C O)) (f : Int → List (Option Nat) → Bool) (ys : List (Term E C O))

/-- An effect (`Effect`), on the row of parameter `p`. `copyCol c p q` writes a data column
from the slot of `q` and `setOwnLit` an owner from a literal.

`each c e m amt f` is one column of a step on every matching row (`Effect::Each`). A present row
`j` of `e` adds to the row `k` of `c`'s entity when `m` holds of the two (`k` the quantifier's slot
0, `j` its slot 1), and a row that some row adds to takes `f old xs`, `xs` what those rows
hold in `amt`. A column each matching row sets has `m` say that `j` is `k`; an amount added to the
row that `j` names has it say that `j`'s key is `k`. The step does not run where `f` is `none`. -/
inductive Eff (E C O : Type) where
  | create (p : Nat)
  | delete (p : Nat)
  | setCol (c : C) (p : Nat) (v : Nat)
  | copyCol (c : C) (p q : Nat)
  | setOwn (o : O) (p q : Nat)
  | setOwnLit (o : O) (p : Nat) (v : Option Nat)
  | chooseCol (c : C) (p : Nat) (vs : List Nat)
  | chooseOwn (o : O) (p : Nat) (vs : List (Option Nat))
  | trans (c : C) (p : Nat) (arms : List (Nat × Nat))
  | each (c : C) (e : E) (m : Pred E C O) (amt : C) (f : Nat → List Nat → Option Nat)
  | tick

/-- A variable of the slot model: an entity's existence, a data column, an owner, the
clock. -/
inductive Var (E C O : Type) where
  | ex (e : E)
  | col (c : C)
  | own (o : O)
  | now
  deriving DecidableEq

variable {K E C O A : Type}

/-! ## What a predicate reads -/

/-- `term_reads`: the variable a term reads, at a parameter, in the successor or at a
quantifier's slot alike, and the clock. -/
def termRd : Term E C O → List (Var E C O)
  | .col c _ => [.col c]
  | .own o _ => [.own o]
  | .now => [.now]
  | _ => []

/-- `pred_reads`: every term's reads, and the existence of every quantified entity. -/
def predRd : Pred E C O → List (Var E C O)
  | .cmp x _ y => termRd x ++ termRd y
  | .inn x ys => termRd x ++ ys.flatMap termRd
  | .calc _ xs => xs.flatMap termRd
  | .not p => predRd p
  | .and p q => predRd p ++ predRd q
  | .or p q => predRd p ++ predRd q
  | .all e p => .ex e :: predRd p
  | .any e p => .ex e :: predRd p
  | .count e p _ _ => .ex e :: predRd p
  | .total e p q _ xs _ ys =>
    .ex e :: (predRd p ++ (predRd q ++ (xs.flatMap termRd ++ ys.flatMap termRd)))
  | .tt => []
  | .ff => []

/-- A reference to the successor. -/
def refNext : Ref → Bool
  | .next _ => true
  | _ => false

/-- A term at the successor. -/
def termNext : Term E C O → Bool
  | .col _ r => refNext r
  | .own _ r => refNext r
  | .index _ r => refNext r
  | _ => false

/-- `Pred::reads_next`: some term is at the successor. -/
def predNext : Pred E C O → Bool
  | .cmp x _ y => termNext x || termNext y
  | .inn x ys => termNext x || ys.any termNext
  | .calc _ xs => xs.any termNext
  | .not p => predNext p
  | .and p q => predNext p || predNext q
  | .or p q => predNext p || predNext q
  | .all _ p => predNext p
  | .any _ p => predNext p
  | .count _ p _ _ => predNext p
  | .total _ p q _ xs _ ys => predNext p || (predNext q || (xs.any termNext || ys.any termNext))
  | .tt => false
  | .ff => false

/-- A cone system at the level of slots. -/
structure Sys (K E C O A : Type) where
  n : K → Nat
  cls : E → K
  pre : E → Bool
  cent : C → E
  cbase : C → Nat
  creset : C → Bool
  cany : C → Bool
  cdom : C → Nat
  child : O → E
  par : O → E
  opt : O → Bool
  obase : O → Option Nat
  ostart : O → Start
  params : A → List (Param E)
  guards : A → List (Pred E C O)
  effs : A → List (Eff E C O)

/-- A state: an existence, a value per column and per owner for every slot, and the clock. -/
structure St (E C O : Type) where
  ex : E → Nat → Ex
  col : C → Nat → Nat
  own : O → Nat → Option Nat
  now : Nat

theorem St.ext' {E C O : Type} {s t : St E C O} (h1 : s.ex = t.ex) (h2 : s.col = t.col)
    (h3 : s.own = t.own) (h4 : s.now = t.now) : s = t := by
  cases s; cases t; cases h1; cases h2; cases h3; cases h4; rfl

/-! ## The semantics: terms, predicates, effects, steps -/

/-- The entity of a parameter. -/
def pent (ps : List (Param E)) (p : Nat) : Option E := (ps[p]?).map Param.entity

/-- The entity of the row a reference names, under the parameters and the quantifiers'
entities (innermost first). -/
def refEnt (ps : List (Param E)) (ctx : List E) : Ref → Option E
  | .param p => pent ps p
  | .next p => pent ps p
  | .bound i => ctx[i]?

/-- The slot a reference names. -/
def slotOf (b : Nat → Nat) (env : List Nat) : Ref → Nat
  | .param p => b p
  | .next p => b p
  | .bound i => (env[i]?).getD 0

/-- The state a reference reads: the successor for `At::Next`, the pre-state otherwise. -/
def stOf (s t : St E C O) : Ref → St E C O
  | .next _ => t
  | .param _ => s
  | .bound _ => s

/-- A term's value: a column's value, an owner's row or `null`, a row's slot. -/
def tval (s t : St E C O) (b : Nat → Nat) (env : List Nat) : Term E C O → Option Nat
  | .col c r => some ((stOf s t r).col c (slotOf b env r))
  | .own o r => (stOf s t r).own o (slotOf b env r)
  | .index _ r => some (slotOf b env r)
  | .lit v => some v
  | .null => none
  | .now => some s.now

/-- A comparison (`compare`): `null` equals only `null` and is never ordered. -/
def Op.ev : Op → Option Nat → Option Nat → Bool
  | .eq, x, y => decide (x = y)
  | .ne, x, y => !decide (x = y)
  | .lt, some x, some y => decide (x < y)
  | .le, some x, some y => decide (x ≤ y)
  | _, _, _ => false

/-- Whether a slot is present. -/
def isPresent (s : St E C O) (e : E) (k : Nat) : Bool :=
  decide (s.ex e k = .present)

/-- The arms of a transition from a value. -/
def tos (arms : List (Nat × Nat)) (v : Nat) : List Nat :=
  (arms.filter (fun a => decide (a.1 = v))).map Prod.snd

/-- The value of the last effect that writes, from the position `i` on. -/
def lastW {β : Type} (f : Nat → Eff E C O → Option β) : Nat → List (Eff E C O) → Option β
  | _, [] => none
  | i, x :: xs => (lastW f (i + 1) xs).or (f i x)

/-- The existence an effect writes at `(e, k)`. -/
def wex [DecidableEq E] (ps : List (Param E)) (b : Nat → Nat) (e : E) (k : Nat) :
    Eff E C O → Option Ex
  | .create p => if pent ps p = some e ∧ b p = k then some .present else none
  | .delete p => if pent ps p = some e ∧ b p = k then some .deleted else none
  | _ => none

/-- The clock an effect writes. -/
def wnow (s : St E C O) : Eff E C O → Option Nat
  | .tick => some (s.now + 1)
  | _ => none

/-- How a slot's existence holds its rows: the present slots, and the lowest absent one. -/
def rows : Rows (Nat → Ex) where
  present f k := f k = .present
  lowestAbsent f k := f k = .absent ∧ ∀ j < k, f j ≠ .absent

/-- What a role binds (`ParamRole::binds_exists`, `candidate_slots`): `Rows.cand`, the
semantics Lemma 6's model gives `Role`, on the existence of the parameter's entity. -/
def roleOk (s : St E C O) (e : E) (k : Nat) (r : Role) : Prop := rows.cand r (s.ex e) k

namespace Sys

variable (S : Sys K E C O A)

/-- A predicate's value on the pre-state `s` and the successor `t`. Quantifiers range over
the present slots of `s` (`expr.rs`, `quantify` and `count`). -/
def eval (s t : St E C O) (b : Nat → Nat) : List Nat → Pred E C O → Bool
  | _, .tt => true
  | _, .ff => false
  | env, .cmp x op y => op.ev (tval s t b env x) (tval s t b env y)
  | env, .inn x ys => ys.any (fun y => decide (tval s t b env x = tval s t b env y))
  | env, .calc f xs => f (xs.map (tval s t b env))
  | env, .not p => !(eval s t b env p)
  | env, .and p q => eval s t b env p && eval s t b env q
  | env, .or p q => eval s t b env p || eval s t b env q
  | env, .all e p => (List.range (S.n (S.cls e))).all
      (fun k => !isPresent s e k || eval s t b (k :: env) p)
  | env, .any e p => (List.range (S.n (S.cls e))).any
      (fun k => isPresent s e k && eval s t b (k :: env) p)
  | env, .count e p op m => op.ev (some ((List.range (S.n (S.cls e))).countP
      (fun k => isPresent s e k && eval s t b (k :: env) p))) (some m)
  | env, .total e p q w xs f ys => f ((List.range (S.n (S.cls e))).map fun k =>
      bif isPresent s e k then w (eval s t b (k :: env) p) (eval s t b (k :: env) q)
        (xs.map (tval s t b (k :: env))) else 0).sum (ys.map (tval s t b env))

/-- The rows of `e` that add to the row `k` under the match `m`. -/
def eachRows (s : St E C O) (sl : Nat → Nat) (e : E) (m : Pred E C O) (k : Nat) : List Nat :=
  (List.range (S.n (S.cls e))).filter fun j => isPresent s e j && S.eval s s sl [k, j] m

/-- Whether a choice's pick is one of its values, and each row's new value is one. -/
def pickOk (s : St E C O) (b : Binding) (i : Nat) : Eff E C O → Prop
  | .chooseCol _ _ vs => ∃ v, b.choice i = some v ∧ v ∈ vs
  | .chooseOwn _ _ vs => b.choice i ∈ vs
  | .trans c p arms => (tos arms (s.col c (b.slot p))).isEmpty = false →
      ∃ v, b.choice i = some v ∧ v ∈ tos arms (s.col c (b.slot p))
  | .each c e m amt f => ∀ k, (S.eachRows s b.slot e m k).isEmpty = false →
      (f (s.col c k) ((S.eachRows s b.slot e m k).map (s.col amt))).isSome = true
  | _ => True

/-- Every choice picks one of its values. -/
def PicksOk (xs : List (Eff E C O)) (s : St E C O) (b : Binding) : Prop :=
  ∀ i x, xs[i]? = some x → S.pickOk s b i x

variable [DecidableEq E] [DecidableEq C] [DecidableEq O]

/-- The column value an effect writes at `(c, k)`. A delete resets the columns `creset`
names (every column but the run marks) and keeps the owners. -/
def wcol (ps : List (Param E)) (b : Binding) (s : St E C O) (i : Nat) (c : C) (k : Nat) :
    Eff E C O → Option Nat
  | .delete p =>
      if S.creset c = true ∧ pent ps p = some (S.cent c) ∧ b.slot p = k then some (S.cbase c)
      else none
  | .setCol c' p v =>
      if c' = c ∧ pent ps p = some (S.cent c) ∧ b.slot p = k then some v else none
  | .copyCol c' p q =>
      if c' = c ∧ pent ps p = some (S.cent c) ∧ b.slot p = k then some (b.slot q) else none
  | .chooseCol c' p _ =>
      if c' = c ∧ pent ps p = some (S.cent c) ∧ b.slot p = k then b.choice i else none
  | .trans c' p arms =>
      if c' = c ∧ pent ps p = some (S.cent c) ∧ b.slot p = k then
        (if (tos arms (s.col c (b.slot p))).isEmpty then none else b.choice i)
      else none
  | .each c' e m amt f =>
      if c' = c then
        (if (S.eachRows s b.slot e m k).isEmpty then none
        else f (s.col c k) ((S.eachRows s b.slot e m k).map (s.col amt)))
      else none
  | _ => none

/-- The owner value an effect writes at `(o, k)`. -/
def wown (ps : List (Param E)) (b : Binding) (i : Nat) (o : O) (k : Nat) :
    Eff E C O → Option (Option Nat)
  | .setOwn o' p q =>
      if o' = o ∧ pent ps p = some (S.child o) ∧ b.slot p = k then some (some (b.slot q))
      else none
  | .setOwnLit o' p v =>
      if o' = o ∧ pent ps p = some (S.child o) ∧ b.slot p = k then some v else none
  | .chooseOwn o' p _ =>
      if o' = o ∧ pent ps p = some (S.child o) ∧ b.slot p = k then some (b.choice i) else none
  | _ => none

/-- The successor of `s` under the action `a` with the binding `b`. -/
def post (a : A) (b : Binding) (s : St E C O) : St E C O where
  ex e k := (lastW (fun _ x => wex (S.params a) b.slot e k x) 0 (S.effs a)).getD (s.ex e k)
  col c k := (lastW (fun i x => S.wcol (S.params a) b s i c k x) 0 (S.effs a)).getD (s.col c k)
  own o k := (lastW (fun i x => S.wown (S.params a) b i o k x) 0 (S.effs a)).getD (s.own o k)
  now := (lastW (fun _ x => wnow s x) 0 (S.effs a)).getD s.now

/-- Every parameter is bound to a slot of its entity that its role admits. -/
def BindOk (ps : List (Param E)) (b : Nat → Nat) (s : St E C O) : Prop :=
  ∀ p q, ps[p]? = some q → b p < S.n (S.cls q.entity) ∧ roleOk s q.entity (b p) q.role

/-- The values an owner of `o` takes: a parent slot, or `null` when it is optional. -/
def ODom (o : O) : Option Nat → Prop
  | none => S.opt o = true
  | some k => k < S.n (S.cls (S.par o))

/-- The initial states (D4): a pre-existing entity's slots are present, a created entity's
absent; an absent row holds base values; a present row's variables start by their `Start`. -/
def Init (s : St E C O) : Prop :=
  (∀ e k, s.ex e k = if S.pre e && decide (k < S.n (S.cls e)) then .present else .absent) ∧
  (∀ c k, s.ex (S.cent c) k = .absent → s.col c k = S.cbase c) ∧
  (∀ c k, s.ex (S.cent c) k = .present →
    if S.cany c then s.col c k < S.cdom c else s.col c k = S.cbase c) ∧
  (∀ o k, s.ex (S.child o) k = .absent → s.own o k = S.obase o) ∧
  (∀ o k, s.ex (S.child o) k = .present →
    match S.ostart o with
    | .base => s.own o k = S.obase o
    | .any => S.ODom o (s.own o k)
    | .identity => s.own o k = some k) ∧
  s.now = 0

/-- The cone system's step relation, labelled by the action and the binding. -/
def lts : LTS (St E C O) (A × Binding) where
  init := S.Init
  step s l t := S.BindOk (S.params l.1) l.2.slot s ∧ S.PicksOk (S.effs l.1) s l.2 ∧
    (∀ φ ∈ S.guards l.1, S.eval s t l.2.slot [] φ = true) ∧ t = S.post l.1 l.2 s

/-! ## The hypotheses -/

/-- A term reads a column or an owner on a row of its own entity. -/
def twf (ps : List (Param E)) (ctx : List E) : Term E C O → Prop
  | .col c r => refEnt ps ctx r = some (S.cent c)
  | .own o r => refEnt ps ctx r = some (S.child o)
  | .index e r => refEnt ps ctx r = some e
  | _ => True

/-- Every term of a predicate is well typed, a quantifier's slot being a row of its entity. -/
def pwf (ps : List (Param E)) : List E → Pred E C O → Prop
  | ctx, .cmp x _ y => S.twf ps ctx x ∧ S.twf ps ctx y
  | ctx, .inn x ys => S.twf ps ctx x ∧ ∀ y ∈ ys, S.twf ps ctx y
  | ctx, .calc _ xs => ∀ x ∈ xs, S.twf ps ctx x
  | ctx, .not p => pwf ps ctx p
  | ctx, .and p q => pwf ps ctx p ∧ pwf ps ctx q
  | ctx, .or p q => pwf ps ctx p ∧ pwf ps ctx q
  | ctx, .all e p => pwf ps (e :: ctx) p
  | ctx, .any e p => pwf ps (e :: ctx) p
  | ctx, .count e p _ _ => pwf ps (e :: ctx) p
  | ctx, .total e p q _ xs _ ys => pwf ps (e :: ctx) p ∧ pwf ps (e :: ctx) q ∧
      (∀ x ∈ xs, S.twf ps (e :: ctx) x) ∧ ∀ y ∈ ys, S.twf ps ctx y
  | _, .tt => True
  | _, .ff => True

/-- An effect writes a column or an owner on a row of its own entity. -/
def ewf (ps : List (Param E)) : Eff E C O → Prop
  | .create p => pent ps p ≠ none
  | .delete p => pent ps p ≠ none
  | .setCol c p _ => pent ps p = some (S.cent c)
  | .copyCol c p _ => pent ps p = some (S.cent c)
  | .chooseCol c p _ => pent ps p = some (S.cent c)
  | .trans c p _ => pent ps p = some (S.cent c)
  | .setOwn o p _ => pent ps p = some (S.child o)
  | .setOwnLit o p _ => pent ps p = some (S.child o)
  | .chooseOwn o p _ => pent ps p = some (S.child o)
  | .each c e m amt _ => S.pwf ps [S.cent c, e] m ∧ S.cent amt = e
  | .tick => True

/-- Well-typedness of every guard and effect. -/
structure WF : Prop where
  guards : ∀ a φ, φ ∈ S.guards a → S.pwf (S.params a) [] φ
  effs : ∀ a x, x ∈ S.effs a → S.ewf (S.params a) x

/-- What the builder gives: a `New` parameter is created by its
action (`build/actions.rs`), and an `Earlier` parameter carries the run-mark conjunct
`mark = k` of `run_marks`, whose base (`none`) is not `k`. No guard that reads the successor
reads a column that a step on every matching row writes (`build/each.rs` refuses one): its value
there depends on more than the column. -/
structure Built : Prop where
  new_create : ∀ a p q, (S.params a)[p]? = some q → q.role = .new → Eff.create p ∈ S.effs a
  earlier_mark : ∀ a p q st, (S.params a)[p]? = some q → q.role = .earlier st →
    ∃ m k, Pred.cmp (.col m (.param p)) .eq (.lit k) ∈ S.guards a ∧ S.cent m = q.entity ∧
      S.cbase m ≠ k
  each_next : ∀ a φ c e m amt f, φ ∈ S.guards a → predNext φ = true →
    Eff.each c e m amt f ∈ S.effs a → Var.col c ∉ predRd φ

end Sys

/-! ## Reading the last write -/

section LastW

variable {β : Type}

theorem lastW_congr {f f' : Nat → Eff E C O → Option β} :
    ∀ (xs : List (Eff E C O)) (j : Nat), (∀ i x, xs[i]? = some x → f (j + i) x = f' (j + i) x) →
      lastW f j xs = lastW f' j xs
  | [], _, _ => rfl
  | x :: xs, j, h => by
    have h0 := h 0 x rfl
    rw [Nat.add_zero] at h0
    have ih := lastW_congr (f := f) (f' := f') xs (j + 1) (fun i y hy => by
      have := h (i + 1) y (by simpa using hy)
      rw [show j + (i + 1) = j + 1 + i by omega] at this; exact this)
    simp only [lastW, ih, h0]

end LastW

end RdraIsh.SymAct
