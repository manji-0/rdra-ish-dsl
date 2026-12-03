# Refinement between two models

<!-- derived-from ../../../docs/cli-reference.md#refines -->

Use `rdra-ish refines` when one model is the protocol another model's use case runs as: a
request, a wait, an acknowledgement, where the other model has one step. The low-level model
names the high-level one in a `refines(...)` block and maps its names:

```rdra
entity Order "Order" {
  id: Int @pk
  status: Enum(draft, placed) @default(draft)
  request: Enum(idle, waiting) @default(idle) @end(idle)
}

usecase Open "Open an order"
usecase SendPlace "Send the place request"
usecase RecvPlaceAck "Receive the acknowledgement"

creates(Open, Order)
updates(SendPlace, Order)
updates(RecvPlaceAck, Order)

condition Drafted "The order is a draft"
holds(Drafted, Order.status == draft)
applies_to(Drafted, SendPlace)

transitions(SendPlace, Order.request, idle -> waiting)
transitions(RecvPlaceAck, Order.request, waiting -> idle)
transitions(RecvPlaceAck, Order.status, draft -> placed)

refines("order.rdra")
  .maps(Order, Order)
  .maps(Order.status, Order.status)
  .maps(Open, Open)
  .maps(RecvPlaceAck, Place)
  .stutter(SendPlace)
```

- `.maps(low, high)` puts this model's name first: an entity, a column `Entity.column`, or a
  use case each of whose steps is a step of the other model's use case.
- `.stutter(UseCase, ...)` lists the use cases that leave the other model's state unchanged.
- Map every entity and every state column of the other model, and every use case of this one.

`samples/refines_order_protocol.rdra` refines `samples/refines_order.rdra`:

```text
$ rdra-ish refines samples/refines_order_protocol.rdra
refines: samples/refines_order.rdra
bounds: 1 instance per entity, Int 0..5, for both models; no state cap, memory 4GiB
checked: 1 initial state, 7 states and 8 steps of this model; 6 mapped steps checked against the steps of the refined model, 0 stutter steps compared with the image; the 2 stutter steps of SendPlace, SendConfirm not compared: they write no mapped variable (Lemma P2)
transfer: the refined model's state rules and `after` assertions, decided by its own search (5 states) at the bounds above, read on this model through the mapping; what holds there holds here at these bounds (R2, R3a of docs/theory/refinement.md)
transferred: Forbidden_Order_0: holds on every reachable state of this model, read through the mapping (R2)
transferred: AfterAssert_Confirm_0: after Confirm: holds, read through the mapping, after every step of RecvConfirmOk that changes the image (R3a)
OK: no errors within 1 instance per entity, Int 0..5
```

Report a failure by its name: `error[RefinesStep]` (a mapped step that is no step of its use
case; the trace of this model to it and the step it should have been follow),
`error[RefinesStutter]` (a stutter that changes the other model's state), `error[RefinesInit]`,
or a mapping error (`RefinesUnmapped`, `RefinesUnknownName`, `RefinesDomainMismatch`,
`RefinesUnsupported`), which stops the run before any state is explored. The verdict holds at
the bounds the `bounds:` line names.

After a passing check `refines` decides the other model's state rules and `after` assertions
there and reports them for this one:

- `transferred: <name>` holds of this model at the `bounds:` line's bounds, read on its rows
  through the map: a state rule on every reachable state, an `after` assertion after every
  step of the use cases mapped to its use case that changes the mapped columns. Report it as
  "holds by refinement", not as a rule of this model.
- `not transferred: <name>` says nothing about this model: the other model breaks the rule
  (its counterexample follows), its search stopped, or the check is a temporal property or a
  `can_reach` goal, which needs this model's own `verify`.

Run `verify` on this model for its own rules, its temporal properties, and its `can_reach`
goals. `--no-transfer` stops after the check.
