import RdraIsh.Deep.Semantics

/-!
# A deep embedding of the language: an example

An order that is placed with a quantity, paid, shipped only with a quantity of at least 1,
and cancelled only while pending. In the language:

```
entity Order "注文" {
  id: Int @pk
  status: Enum(pending, paid, shipped) @default(pending)
  qty: Int @null
}
creates(Place, Order)
sets(Place, Order.qty == present)
transitions(Pay, Order.status, pending -> paid)
transitions(Ship, Order.status, paid -> shipped)
deletes(Cancel, Order)
holds(HasQty, Order.qty >= 1)
applies_to(HasQty, Ship)
holds(Pending, Order.status == pending)
applies_to(Pending, Cancel)
forbidden(Order, status == shipped, qty == 0)
forbidden(Order, status == paid, qty == 0)
```

`id` has no variable (D2: a non-null Int column not read as a number). At one slot and
`Int 0..2` the semantics reaches 10 states, and of the two rules only `Forbidden_Order_1`
breaks: a paid order may hold quantity 0, a shipped one may not. `rdra-ish verify
--instance-count 1 --int-range-max 2 --certify` on the model above prints the same: a cone
of 10 states, `Forbidden_Order_1` violated, and the system equal to the semantic reference.
-/

namespace RdraIsh.Deep.ExampleShop

open RdraIsh.Deep

def order : Ent :=
  { name := "Order",
    cols := [{ name := "status", ty := .enum ["pending", "paid", "shipped"], nullable := false },
             { name := "qty", ty := .int, nullable := true }] }

def status (v : String) : Expr := .atom { col := 0, op := .eq, rhs := .lit (.enum v) }

def qtyIs (n : Int) : Expr := .atom { col := 1, op := .eq, rhs := .lit (.int n) }

def shop : Model :=
  { ents := [order],
    acts := [
      { name := "Place", ent := 0, kind := .create,
        writes := [{ col := 1, choices := [{ val := .null, isPresent := true }] }] },
      { name := "Pay", ent := 0, kind := .update,
        writes := [{ col := 0,
                     choices := [{ val := .enum "paid", source := some (.enum "pending") }] }] },
      { name := "Ship", ent := 0, kind := .update,
        guard := Guard.row (.atom { col := 1, op := .ge, rhs := .lit (.int 1) }),
        writes := [{ col := 0,
                     choices := [{ val := .enum "shipped", source := some (.enum "paid") }] }] },
      { name := "Cancel", ent := 0, kind := .delete, guard := Guard.row (status "pending") }],
    rules := [
      Rule.forbidden "Forbidden_Order_0" 0 [status "shipped", qtyIs 0],
      Rule.forbidden "Forbidden_Order_1" 0 [status "paid", qtyIs 0]] }

def β : Bounds := { slots := fun _ => 1, intMax := 2 }

/-- The search reaches 10 states, as the Rust tool's cone does. -/
theorem explored_states : (shop.explore β 100).length = 10 := by decide

/-- Only `Forbidden_Order_1` breaks. -/
theorem violated_rules : shop.violated β 100 = ["Forbidden_Order_1"] := by decide

end RdraIsh.Deep.ExampleShop

/-!
## An example with a key

An order with lines: at most two lines per order, and an order is dropped only when no line
names it (`.on_delete` unset restricts the delete, D9). In the language:

```
entity Order "注文" { id: Int @pk }
entity Line "明細" { id: Int @pk }
creates(Open, Order)
deletes(Drop, Order)
creates(AddLine, Line)
deletes(RemoveLine, Line)
relate(Line, Order, 0..2:1)
```

The key adds `MaxCard_Line_Order` and `DanglingKey_Line_Order` (D16). At one order slot,
three line slots and `Int 0..1` the semantics reaches 20 states and breaks only
`MaxCard_Line_Order`, three lines on one order; `rdra-ish verify --instances Order=1
--instances Line=3 --int-range-max 1` prints the same for the rules' cone, which here is the
whole system. (With a `status` column that no rule reads, the semantics has 35 states and the
cone, which leaves the column out, still 20.) `DanglingKey_Line_Order` holding is no
accident of this model: `dangling_holds` proves it for every created child of a restricting
key.
-/

namespace RdraIsh.Deep.ExampleLines

open RdraIsh.Deep

def orderEnt : Ent := { name := "Order", cols := [] }

def lineEnt : Ent :=
  { name := "Line", cols := [], keys := [{ parent := 0, most := some 2 }] }

def lines : Model :=
  { ents := [orderEnt, lineEnt],
    acts := [
      { name := "Open", ent := 0, kind := .create },
      { name := "Drop", ent := 0, kind := .delete },
      { name := "AddLine", ent := 1, kind := .create },
      { name := "RemoveLine", ent := 1, kind := .delete }] }

def β : Bounds := { slots := fun e => if e = 0 then 1 else 3, intMax := 1 }

/-- The key adds the two rules D16 names. -/
theorem key_rules :
    lines.keyRules.map (·.name) = ["MaxCard_Line_Order", "DanglingKey_Line_Order"] := by decide

/-- The search reaches 20 states, as the Rust tool's run does. -/
theorem explored_states : (lines.explore β 200).length = 20 := by decide

/-- Only `MaxCard_Line_Order` breaks. -/
theorem violated_rules : lines.violated β 200 = ["MaxCard_Line_Order"] := by decide

def twoEach : Bounds := { slots := fun _ => 2, intMax := 1 }

def standing : Model := { ents := [orderEnt, lineEnt], acts := [] }

def standingOptional : Model :=
  { ents := [orderEnt, { lineEnt with keys := [{ parent := 0, optional := true }] }], acts := [] }

/-- D4, clause 3, **Any**: with both entities pre-existing (no action creates either), each of
two line slots starts naming either of two order slots, so there are `2 * 2` initial states;
under `.optional()` a line may also start unlinked, `3 * 3`. -/
theorem any_starts :
    (standing.inits twoEach).length = 4 ∧ (standingOptional.inits twoEach).length = 9 := by
  decide

end RdraIsh.Deep.ExampleLines

/-!
## An example with a guard on the parent and a quantifier rule

A customer places an order only while active and with no open order; a deactivated customer
should have no open order. In the language:

```
entity Customer "顧客" { id: Int @pk  active: Bool @default(true) }
entity Order "注文" { id: Int @pk  status: Enum(open, done) @default(open) }
relate(Order, Customer, N:1)
creates(Place, Order)
transitions(Finish, Order.status, open -> done)
sets(Deactivate, Customer.active == false)
holds(NoOpen, Customer.active == true).none(Order.status == open)
applies_to(NoOpen, Place)
invariant(Customer).when(active == false).none(Order.status == open)
```

`Place` creates an order, so `NoOpen`'s atom on the customer reads the parent the new order is
bound to (`At.parent`), and its `.none` counts, on the pre-state, the open orders that name
that customer (`Linked.down`). The rule is the quantifier rule `Quantifier_Customer_0`. At one
customer slot, two order slots and `Int 0..1` the semantics reaches 10 states and breaks the
rule: place an order, then deactivate the customer. `rdra-ish verify --instances Customer=1
--instances Order=2 --int-range-max 1` prints the same; its semantic reference does not
compare (a quantifier rule is outside its subset).
-/

namespace RdraIsh.Deep.ExampleQuant

open RdraIsh.Deep

def customer : Ent :=
  { name := "Customer", cols := [{ name := "active", ty := .bool, nullable := false,
                                   default := some (.bool true) }] }

def order : Ent :=
  { name := "Order",
    cols := [{ name := "status", ty := .enum ["open", "done"], nullable := false }],
    keys := [{ parent := 0 }] }

def isActive (b : Bool) : Expr := .atom { col := 0, op := .eq, rhs := .lit (.bool b) }

def isOpen : Expr := .atom { col := 0, op := .eq, rhs := .lit (.enum "open") }

/-- `.none(Order.status == open)` over the orders that name the row. -/
def noOpenOrder : Quant := { count := .none, ent := 1, linked := .down 0, body := isOpen }

def shop : Model :=
  { ents := [customer, order],
    acts := [
      { name := "Place", ent := 1, kind := .create,
        guard := [{ place := .parent 0, body := isActive true, quants := [noOpenOrder] }] },
      { name := "Finish", ent := 1, kind := .update,
        writes := [{ col := 0,
                     choices := [{ val := .enum "done", source := some (.enum "open") }] }] },
      { name := "Deactivate", ent := 0, kind := .update,
        writes := [{ col := 0, choices := [{ val := .bool false }] }] }],
    rules := [{ name := "Quantifier_Customer_0", body := .quant 0 (isActive false) noOpenOrder }] }

def β : Bounds := { slots := fun e => if e = 0 then 1 else 2, intMax := 1 }

/-- The search reaches 10 states, as the Rust tool's run does. -/
theorem explored_states : (shop.explore β 100).length = 10 := by decide

/-- The quantifier rule breaks. -/
theorem violated_rules : shop.violated β 100 = ["Quantifier_Customer_0"] := by decide

end RdraIsh.Deep.ExampleQuant

/-!
## An example with variations, `chooses` and a copy from the parent

```
variation Plan "プラン" { free "無料"  pro "有料" }
variation Method "支払方法" { cash "現金"  card "カード" }
entity Customer "顧客" { id: Int @pk  plan: Plan }
entity Order "注文" { id: Int @pk  plan: Plan  method: Method }
relate(Order, Customer, N:1)
creates(Place, Order)
sets(Place, Order.plan == Customer.plan)
chooses(Switch, Order.method)
forbidden(Order, plan == pro, method == cash)
```

The pre-existing customer starts on either plan (D4, clause 2). `Place` binds it as the new
order's parent, copies its plan (D8, a copy from the parent on the join key), and forks over
the payment methods it does not write (D8); `Switch` chooses any method. At one slot each the
semantics reaches 6 states, two initial states each with no order or an order paid either way,
and breaks the rule. `rdra-ish verify --instances Customer=1 --instances Order=1
--int-range-max 1` prints the same; its semantic reference does not compare (`chooses` is
outside its subset).
-/

namespace RdraIsh.Deep.ExampleVariation

open RdraIsh.Deep

def plan : Ty := .variation ["free", "pro"]

def customer : Ent :=
  { name := "Customer", cols := [{ name := "plan", ty := plan, nullable := false }] }

def order : Ent :=
  { name := "Order",
    cols := [{ name := "plan", ty := plan, nullable := false },
             { name := "method", ty := .variation ["cash", "card"], nullable := false }],
    keys := [{ parent := 0 }] }

def is (col : Nat) (v : String) : Expr := .atom { col, op := .eq, rhs := .lit (.enum v) }

def shop : Model :=
  { ents := [customer, order],
    acts := [
      { name := "Place", ent := 1, kind := .create,
        writes := [{ col := 0, choices := [{ val := .null, copy := some (.parent 0 0) }] }] },
      { name := "Switch", ent := 1, kind := .update,
        writes := [{ col := 1, choices := [{ val := .enum "cash" }, { val := .enum "card" }] }] }],
    rules := [Rule.forbidden "Forbidden_Order_0" 1 [is 0 "pro", is 1 "cash"]] }

def β : Bounds := { slots := fun _ => 1, intMax := 1 }

/-- The pre-existing customer starts on either plan: two initial states. -/
theorem initial_states : (shop.inits β).length = 2 := by decide

/-- The search reaches 6 states, as the Rust tool's run does. -/
theorem explored_states : (shop.explore β 100).length = 6 := by decide

/-- The rule breaks: a pro customer's order paid in cash. -/
theorem violated_rules : shop.violated β 100 = ["Forbidden_Order_0"] := by decide

end RdraIsh.Deep.ExampleVariation

/-!
## Examples of use cases that write two entities

```
entity Order "注文" { id: Int @pk }
entity Line "明細" { id: Int @pk }
relate(Line, Order, N:1)
creates(Place, Order)
creates(Place, Line)
creates(AddLine, Line)
deletes(Cancel, Order)
deletes(Cancel, Line)
```

`Place` creates an order and its first line in one step, the line under the new order;
`Cancel` deletes an order together with one line of it, which spares that line from the
order's delete guard (D9). At two slots each the semantics reaches 8 states and
`DanglingKey_Line_Order` holds, as `rdra-ish verify --instances Order=2 --instances Line=2
--int-range-max 1` reports.

A use case that creates a line while it deletes the line's order (`creates(Swap, Line)`,
`deletes(Swap, Order)`) passes the guard, since the new line is not present before the step,
and leaves the line naming a deleted order: the semantics breaks `DanglingKey_Line_Order`,
in 8 states, as `rdra-ish verify` does. `dangling_holds` excludes such a use case.
-/

namespace RdraIsh.Deep.ExampleTwo

open RdraIsh.Deep

def orderEnt : Ent := { name := "Order", cols := [] }

def lineEnt : Ent := { name := "Line", cols := [], keys := [{ parent := 0 }] }

def shop : Model :=
  { ents := [orderEnt, lineEnt],
    acts := [
      { name := "Place", ent := 0, kind := .create,
        other := some { ent := 1, kind := .create, link := .parentOf 0 } },
      { name := "AddLine", ent := 1, kind := .create },
      { name := "Cancel", ent := 0, kind := .delete,
        other := some { ent := 1, kind := .delete, link := .parentOf 0 } }] }

def swap : Model :=
  { ents := [orderEnt, lineEnt],
    acts := [
      { name := "Open", ent := 0, kind := .create },
      { name := "Swap", ent := 1, kind := .create,
        other := some { ent := 0, kind := .delete, link := .childOf 0 } }] }

def β : Bounds := { slots := fun _ => 2, intMax := 1 }

/-- `Place` and `Cancel`: 8 states, as the Rust tool's run does. -/
theorem explored_states : (shop.explore β 100).length = 8 := by decide

/-- `DanglingKey_Line_Order` holds. -/
theorem no_violation : shop.violated β 100 = [] := by decide

/-- `Swap`: 8 states, as the Rust tool's run does. -/
theorem swap_states : (swap.explore β 100).length = 8 := by decide

/-- Creating a line while deleting its order breaks `DanglingKey_Line_Order`. -/
theorem swap_violated : swap.violated β 100 = ["DanglingKey_Line_Order"] := by decide

end RdraIsh.Deep.ExampleTwo

/-!
## An example of a split use case

```
entity Order "注文" { id: Int @pk  status: Enum(open, paid) @default(open) }
entity Receipt "領収書" { id: Int @pk }
creates(Place, Order)
transitions(Checkout, Order.status, open -> paid)
creates(Checkout, Receipt)
forbidden(Order, status == paid)
```

No key joins the order and the receipt, so `Checkout`'s writes form two transaction groups
and it is the steps `Checkout_1` (the order) and `Checkout_2` (the receipt) (D6, D10). The
order carries the run mark: `Checkout_1` binds an order in no run and marks it `1`;
`Checkout_2` binds the order marked `1` as its `Earlier` row, creates the receipt, and ends
the run. At one slot each the semantics reaches 4 states: no order; an open order; a paid
order in the middle of the run; a paid order with its receipt and the run ended. The rule
breaks after `Checkout_1`. `rdra-ish verify --instances Order=1 --instances Receipt=1
--int-range-max 1` prints the same: 4 states, the rule broken by `Place` then `Checkout_1`.
-/

namespace RdraIsh.Deep.ExampleSplit

open RdraIsh.Deep

def shop : Model :=
  { ents := [{ name := "Order",
               cols := [{ name := "status", ty := .enum ["open", "paid"], nullable := false }] },
             { name := "Receipt", cols := [] }],
    acts := [{ name := "Place", ent := 0, kind := .create }],
    splits := [{ name := "Checkout",
                 steps := [
                   { name := "Checkout_1", ent := 0, kind := .update,
                     writes := [{ col := 0, choices := [{ val := .enum "paid",
                                                          source := some (.enum "open") }] }] },
                   { name := "Checkout_2", ent := 1, kind := .create }] }],
    rules := [Rule.forbidden "Forbidden_Order_0" 0
               [.atom { col := 0, op := .eq, rhs := .lit (.enum "paid") }]] }

def β : Bounds := { slots := fun _ => 1, intMax := 1 }

/-- The search reaches 4 states, as the Rust tool's run does. -/
theorem explored_states : (shop.explore β 100).length = 4 := by decide

/-- The rule breaks. -/
theorem violated_rules : shop.violated β 100 = ["Forbidden_Order_0"] := by decide

/-- At two slots each, where two runs may overlap, 13 states, as the Rust tool's run does. -/
theorem explored_states_two :
    (shop.explore { slots := fun _ => 2, intMax := 1 } 1000).length = 13 := by decide

end RdraIsh.Deep.ExampleSplit
