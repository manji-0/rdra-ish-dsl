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
  .variant(Order.request == idle)
```

- `.maps(low, high)` puts this model's name first: an entity, a column `Entity.column`, or a
  use case each of whose steps is a step of the other model's use case.
- `.stutter(UseCase, ...)` lists the use cases that leave the other model's state unchanged.
- Map every entity and every state column of the other model, and every use case of this one.
- `.variant(cond, ...)` is needed only to carry the other model's `eventually` and `leads_to`
  over: the number of rows that meet the conditions, summed, must fall on every stutter step.
  Count what each stutter uses up, such as the orders with no request out, which each send
  lowers.
- `.invariant(r, ...)`, optionally followed by `.when(g, ...)`, states a fact of this model's
  reachable rows, read as `invariant(E).when(g...).then(r...)`. Declare one when a mapped use
  case reads less than the use case it maps to, and the difference holds only on the states
  this model reaches: with it `refines` proves the refinement for any number of rows with z3,
  use case by use case, instead of at the bounds by a search. Above, every waiting order is a
  draft: `.invariant(Order.status == draft).when(Order.request == waiting)`.

`samples/refines_order_protocol.rdra` refines `samples/refines_order.rdra`. The protocol sample's `RecvConfirmOk` does not read `paid`, and `Confirm` needs it, so it
declares that a placed order waits for confirmation only once paid. With z3 on PATH:

```text
$ rdra-ish refines samples/refines_order_protocol.rdra
refines: samples/refines_order.rdra
bounds: 1 instance per entity, Int 0..5, for both models; no state cap, memory 6GiB
...
invariant: inductive: Order.paid == true when Order.request == waiting, Order.status == placed
invariant: lemma: an absent Order row holds base values
invariant: lemma: no Order row is ever deleted
invariant: Definition P under the invariant: initial states: map to initial states; RecvPlaceAck -> Place: holds; RecvConfirmOk -> Confirm: holds; Open -> Open: holds; Pay -> Pay: holds; SendPlace, SendConfirm: stutters discharged by their write sets (Lemma P2)
invariant: the lifted conditions held to 18 native moves of this model at these bounds, from the 7 states its search reaches and the 12 states where the invariant and its lemmas hold, reached or not
checked: 1 initial state, 7 states and 8 steps of this model; 6 mapped steps checked against the steps of the refined model, 0 stutter steps compared with the image; the 2 stutter steps of SendPlace, SendConfirm not compared: they write no mapped variable (Lemma P2)
refinement: established by the invariant (R6), with z3, for any number of rows at Int 0..5
variant: the number of rows that meet Order.request == idle (0 to 1 on the reached states) falls on each of the 2 stutter steps that change the state (P3)
transfer: the refined model's state rules, `after` assertions and temporal properties, decided by its own search (5 states) at the bounds above, the liveness properties under WF_vars(Next) alone, read on this model through the mapping; what holds there holds here at these bounds (R2, R3, R3a, R4a, R14′ and R15′ of docs/theory/refinement.md)
transferred: Forbidden_Order_0: holds on every reachable state of this model, read through the mapping, for any number of rows at Int 0..5 (R2 with the refinement by the invariant and the refined model's proof of it)
transferred: AfterAssert_Confirm_0: after Confirm: holds, read through the mapping, after every step of RecvConfirmOk that changes the image (R3a)
transferred: PaidStaysPaid: holds of every step of this model, a stutter included, read through the mapping (R3)
transferred: PaidBeforeConfirmed: holds of every finite trace of this model, read through the mapping (R4a)
transferred: PlacedConfirmed: holds of this model under WF_vars(Next), read through the mapping (R15′)
transferred: OrderConfirmed: holds of this model under WF_vars(Next), read through the mapping (R15′)
OK: no errors within 1 instance per entity, Int 0..5
```

Report a failure by its name: `error[RefinesStep]` (a mapped step that is no step of its use
case; the trace of this model to it and the step it should have been follow),
`error[RefinesStutter]` (a stutter that changes the other model's state),
`error[RefinesVariant]` (a stutter step the variant does not fall on), `error[RefinesInit]`,
or a mapping error (`RefinesUnmapped`, `RefinesUnknownName`, `RefinesDomainMismatch`,
`RefinesUnsupported`), which stops the run before any state is explored. The verdict holds at
the bounds the `bounds:` line names, unless the `refinement:` line says the invariant
established it `for any number of rows`.

With an invariant, its own failures come first: `error[RefinesInvariant]` (a step breaks a
condition from a state of the invariant: strengthen or fix the condition),
`error[RefinesInvariantInit]` (an initial state breaks it), and `error[RefinesLocalStep]` (from
a state of the invariant, a mapped step is no step of its use case: the invariant is too weak,
or the mapping is wrong; the state is shown). When the search still passes, the `refinement:`
line says `by the search (R6a) at these bounds`, everything transfers at the bounds, and the run
exits 1 for the invariant's error. Without z3 the invariant is checked on its states at the
bounds (`--bounded` forces this), and the line says so.

After a passing check `refines` decides the other model's state rules, `after` assertions,
`always`, `stable`, `unchanged` and `precedes` properties, and, under `WF_vars(Next)` alone,
`eventually` and `leads_to` properties there, and reports them for this one:

- `transferred: <name>` holds of this model at the `bounds:` line's bounds (for any number of
  rows, when the line says so), read on its rows through the map: a state rule on every reachable state, an `after` assertion after every
  step of the use cases mapped to its use case that changes the mapped columns, an `always`
  on every reachable state, a `stable` or `unchanged` on every step (the stutters too), a
  `precedes` on every trace. Report it as
  "holds by refinement", not as a rule of this model. A liveness property transferred `under
  WF_vars(Next) (R15′)` holds of every behaviour of this model that keeps moving while it can;
  one transferred `on every behaviour of this model that never stops (R14′)` says nothing of a
  behaviour that stops, since this model can stop where the other one moves (a `note:` shows
  where).
- `not transferred: <name>` says nothing about this model: the other model breaks the rule
  (its counterexample follows), its search stopped, a liveness property has no variant, a
  failed one, or a mapped step that leaves the other model's state unchanged (a `note:`), the
  other model needs the property's `.fair(...)`, or the check is a `can_reach` goal, which
  needs this model's own `verify`.

Run `verify` on this model for its own rules, its temporal properties, and its `can_reach`
goals. `--no-transfer` stops after the check.

`verify` on this model leaves to the refinement a check of its own that is one of the other
model's read through the map: a `forbidden`, `invariant`, `required` or `exclusive` rule of one
entity, or a property without `.fair(...)`, written as the other model's with each mapped
column in place of the one it maps to. It checks the refinement at its own bounds first and
reads the other model's verdict there; such a check prints, before `result:`,

```text
transferred: Forbidden_Order_0: ok (by refinement: Forbidden_Order_0 on refines_order.rdra, R2)
```

and no cone or TLC run explores it. Report it as "holds by refinement". A check written with
the same column names but mapped to other columns is another check, and `verify` explores it.
The plan's `refines:` line says what the block decided, or why it decided nothing.
`--no-refines-skip` explores every check here.

## A protocol written as an overlay

When the low-level model is a protocol layer (HTTP, an OIDC redirect) over an app model, do not
write the app model's entities, conditions and rules again. An `overlays(...)` block takes their
place: the file holds the columns, use cases and guards the layer adds, and says which use cases
of the app model its steps implement, `.implements(Place).by(SendPlace, RecvPlaceAck).commit(RecvPlaceAck)`.
The tool reads the app model beside it, builds the whole low-level model, derives the mapping, and
`rdra-ish refines` decides the pair as above. `samples/refines_order_overlay.rdra` is
`samples/refines_order_protocol.rdra` written this way, and `refines` gives the same verdict
on it.

- The commit step inherits what the use case it implements does (its transitions and sets) and none of
  its guards: state each check where it happens in the layer. A check made only on the client
  fails as `RefinesStep`, with the trace.
- A layer may guard the app model's own use cases and add columns to its entities, and writes only
  columns and entities it adds (`OverlayEffect` otherwise).
- `refines` also fails an overlay whose commit step never runs (`RefinesNeverRuns`) or that reaches a
  state no step leaves where the app model can move (`RefinesStuck`): such an overlay refines the
  app model by doing nothing.
- `rdra-ish refines --print-elaborated` prints the low-level model and the whole mapping as
  plain `.rdra`, to read what the tool built.
- A request with retries is an entity of the layer, keyed N:1 to the app's row and created by the
  send, so a row can have several requests and a duplicate. Add `.retries(n)` after `.commit(C)`
  to send at most `n + 1` per row: the tool adds the counter `<u>_tries` to the row and a variant,
  and `refines` checks the variant and then transfers the app model's `eventually` and `leads_to`.
  A retry that resends the same request row escapes the counter and fails as `RefinesVariant`; a
  duplicate handled as a commit after the row moved on fails as `RefinesStep`. Give the request
  `n + 1` slots per row (`--instances PayRequest=3`). `samples/refines_order_retry.rdra` pays an
  order this way.
