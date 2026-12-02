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
checked: 1 initial state, 6 states and 5 steps of this model; 3 mapped steps checked against the steps of the refined model, 0 stutter steps compared with their image; SendPlace, SendConfirm write no mapped variable, so their 2 stutter steps were not compared (Lemma P2)
OK: no errors within 1 instance per entity, Int 0..5
```

Report a failure by its name: `error[RefinesStep]` (a mapped step that is no step of its use
case; the trace of this model to it and the step it should have been follow),
`error[RefinesStutter]` (a stutter that changes the other model's state), `error[RefinesInit]`,
or a mapping error (`RefinesUnmapped`, `RefinesUnknownName`, `RefinesDomainMismatch`,
`RefinesUnsupported`), which stops the run before any state is explored. The verdict holds at
the bounds the `bounds:` line names. `refines` does not yet report the other model's rules as
holding of this one: run `verify` on each model for its own rules.
