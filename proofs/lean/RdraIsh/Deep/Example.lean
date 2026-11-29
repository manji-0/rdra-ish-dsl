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
        guard := .atom { col := 1, op := .ge, rhs := .lit (.int 1) },
        writes := [{ col := 0,
                     choices := [{ val := .enum "shipped", source := some (.enum "paid") }] }] },
      { name := "Cancel", ent := 0, kind := .delete, guard := status "pending" }],
    rules := [
      Rule.forbidden "Forbidden_Order_0" 0 [status "shipped", qtyIs 0],
      Rule.forbidden "Forbidden_Order_1" 0 [status "paid", qtyIs 0]] }

def β : Bounds := { slots := fun _ => 1, intMax := 2 }

/-- The search reaches 10 states, as the Rust tool's cone does. -/
theorem explored_states : (shop.explore β 100).length = 10 := by decide

/-- Only `Forbidden_Order_1` breaks. -/
theorem violated_rules : shop.violated β 100 = ["Forbidden_Order_1"] := by decide

end RdraIsh.Deep.ExampleShop
