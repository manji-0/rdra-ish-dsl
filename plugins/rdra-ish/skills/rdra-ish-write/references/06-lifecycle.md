# Step 6: Lifecycle

<!-- derived-from ../../../docs/incremental-modeling.md#stage-6-lifecycle -->

Say which use case moves each state, which events and timers start other work, which
conditions guard a use case, and which columns each use case changes. A use case drives
every state change, as in the 遷移UC column of an RDRA state sheet; an event only connects
use cases, or a use case and an external system. `check` then explores the reachable
states.

## Ask

<!-- stage-spec: asks lifecycle -->
- Which Enum column and variants represent lifecycle state?
- Which use case causes each state change?
- Does any event start another BUC, and is the concrete entry use case known yet?
- Which nullable or boolean fields change together with the lifecycle?
- Are the Enum variants the states you want to see? Diagrams derive one state per variant.
<!-- /stage-spec -->

Also ask which values an actor merely chooses, which schedules start a use case, which
business rule (条件) decides when a use case may run, and which states are end states.

## States

- Write `transitions(UseCase, Entity.col, from -> to)` for each edge. Each variant a
  `transitions` names, and each value a creating use case sets, is a state.
- `transitions(Cancel, Order.status, (pending, held) -> cancelled)` is one arm per source.
- Several arms of one use case from one state are the actor's choice: a run takes one arm.
- An entity may have several lifecycle columns, each its own state model. A use case that
  moves two takes one arm of each in one step, so it runs only where both have an arm.
- Mark a state an instance may rest in, though an arm leaves it, with `@end(free)` on the
  column; otherwise `check` reports a deadlock there. A state no arm leaves is an end state
  already, and `@end` on it draws `lint` `end-redundant`.

## Events and timers

- Declare an `event` with `raises(UseCase, Event)` only when something consumes it:
  `triggers`, or `outbox(Event)` for a publication outside the model.
- For a downstream BUC, write `triggers(Event, TargetBuc)` first. Once the entry use case is
  known, add `contains(TargetBuc, EntryUseCase)` and `triggers(Event, EntryUseCase)`, and
  keep the BUC-level trigger. The entry use case runs after a raise as often as its states
  allow; `triggers(Event, EntryUseCase).counted(2)` makes it once per raise, with a queue
  of 2 (`verify` checks `EventOverflow_<E>_<Event>_<EntryUseCase>`).
- An event has happened or has not: a raise is never used up, and does not say which message was
  handled. Where a message can fail, be sent again or arrive twice, make it an entity with a state,
  created in the step that causes it, and let a timer run the use case that handles it (the example
  below).
- An external system receives with `triggers(Event, ExtSystem)` and sends with
  `raises(ExtSystem, Event)`.
- A schedule is a `timer` with `triggers(Timer, UseCase)`, the use case in a BUC. A timer
  has no parameter: its use case's guards pick the rows.

## Conditions

A `condition` is an RDRA 条件. With only `combines` it is a trace link. With
`holds(Cond, Entity.col == value, ...)` and `applies_to(Cond, UseCase)` it guards the use
case in `check`, `verify`, and the TLA+ export; a body applied to a use case that writes
nothing is `UnbindableCondition`.

- Guard one arm, not the use case, with `transitions(..).when(Cond)`, or one pickable value
  with `chooses(UC, E.col, value).when(Cond)`. Keep one use case; do not split it per value.
  An arm the guard never lets run warns `ArmNeverTaken` (`Arm_<UseCase>_<from>_<to>`); a
  value never chosen warns `ValueNeverChosen`.
- A body that reads a related entity follows the `relate`; name one of two keys with
  `.role(r)` after the body. "No related row" is `.none(Related)`.
  A quantifier counts the rows linked to the rows its own body compares, or its `.along` path
  names, not to every row the use case binds: name the row you mean, alone when no column
  matters: `holds(Free, Seat).none(Hold.status == held)`.
- A body reads an updated row as it was before the step. Limit the value the caller gives with
  `given(Entity.col)`: `holds(Higher, given(Listing.price) > Listing.price)`, on a use case with
  `chooses(RaisePrice, Listing.price)`.
- Compare keys to say who may act: `holds(NotOwn, Employee.id != Request.requester_id)`, with
  `requester_id` a declared column the relate adopts with `.key(requester_id)`. The same
  comparison in a quantifier finds the row of a pair:
  `holds(NotLiked, Person, Post).none(Like.post_id == Post.id)`. When both keys name one entity,
  compare the other rows with the new one: `.none(Follow).same(follower_id, followee_id)` counts
  only other rows with the same values in these columns. `.has` and the counts take `.same` too.
  A `String` column in it is `UnsupportedComparison`.
- To act on the first or the last of several rows, compare the others by order:
  `holds(First, Entry.status == waiting).none(Entry.status == waiting).same(queue_id).below(ticket)`
  lets `Call` take the lowest waiting ticket of its queue. `.above(amount)` is the other way round, for the
  highest bid or the latest version.
- An entity two hops away needs the path:
  `holds(SettlementSigned, Settlement.status == agreed).along(Claim, ClaimCase, Settlement)`.
  Without it the guard reads any row, and `check` warns `UnjoinedGuardRead`.
- Two siblings of one parent row take one path ending in a brace:
  `holds(CanRefresh, AccessToken.status == expired, RefreshToken.status == active).along(AppSession, Grant, {AccessToken, RefreshToken})`.
  Do not split it into two conditions with one path each: from a row the use case does not
  bind, each finds its own parent.

## Effects

- `sets(UseCase, Entity.col == value)` for an Enum without `transitions`, a `Bool`, a
  `@null` column (`present` or `null`), an Int, or a Date. A `sets` on a column `transitions`
  drives is an error unless the use case creates the entity.
- A `Date` or `DateTime` takes the current time or a date worked out from it:
  `sets(Open, Ticket.opened_at == now)`, `sets(Open, Ticket.due_at == now + hours(4))`,
  `sets(Renew, Sub.ends_on == Sub.ends_on + days(30))`. The units are `days`, `hours` and `minutes`
  (`days` alone on a `Date`); a month has no fixed length, so let the caller give such a date with
  `chooses`. Do not write a number of the clock (`== 3`) for a deadline.
  Read the `clock:` line of `verify`: on `ClockTooShort` raise `--int-range-max` as it says.
- One `sets` per value with `.when(Cond)` lets the row pick:
  `sets(Extend, Extension.due_on == 3).when(ExpertInquiry)`. Keep the guards disjoint; an
  unguarded `sets` beside them is `ConflictingEffects`.
- A variation column takes any value on a created row, null too under `@null`, whatever its
  `@default`, unless the creating use case `sets` it. An update keeps the value unless the use
  case lets the actor pick again: `chooses(UseCase, Entity.col)`, or one
  `chooses(UseCase, Entity.col, value)`
  line per offered value, never both forms (`ChoosesMixedForms`). `chooses` and `sets` on
  one column in one use case are an error.
- An update keeps every column no line writes. For a value the caller gives, such as a new name
  or quantity, write `chooses(UseCase, Entity.col)` on a column of any type but an inline Enum
  or a key (`ChoosesKey`). Only a variation lists its values.
- For a key the caller gives, such as a product code, write `chooses(UseCase, Entity.key)` on
  each use case that creates the row. `verify` takes it as unique, and the service must refuse
  a key that a row has.
- Copy a value from a row the step binds: `sets(Register, Permit.kind == Application.kind)`.
  The source is an entity the use case writes, or the target's parent through a `relate`;
  any other is `UnboundCopySource`. Both columns hold one set of values
  (`SetsCopyMismatch`).
- Add to a counter: `sets(Visit, Counter.n == Counter.n + 1)`, or `- 1`. The base is the
  same column of the same row, an `Int`, `Money` or `Decimal` without `@null`, on a row the
  use case updates. The step runs only while the result stays in the Int range; z3 has no
  top, so a rule only the top keeps true stays unproved. Generated code keeps the same top
  unless the column has a `@range`, whose top it takes, or `[code.ceilings]` raises it (skill
  `rdra-ish-implement`).
- Add or take the value of another row's column:
  `sets(PlaceOrder, Product.stock == Product.stock - OrderLine.qty)`. Both columns are an `Int`
  without `@null`; the row is found as a copy's source. A stock too low refuses the use case.
- For a price times a quantity, name the product as a `@derived` column and read that one:
  `amount: Int @derived(qty * price)` with
  `sets(PlaceOrder, Account.balance == Account.balance - OrderLine.amount)`. A `sets` takes no `*`. Copy it
  (`sets(PlaceOrder, OrderLine.charged == OrderLine.amount)`) where the number must stay when `price`
  changes. The step runs only while the result fits the Int range, so raise `--int-range-max` for a
  product.
- Leave one column plus or minus another in a third:
  `sets(IssueInvoice, Invoice.total == Invoice.net + Invoice.tax)`, all three an `Int` without
  `@null`. On an existing row both are read before the step, so a step that also writes `net` adds
  the old one. For a value that always follows, write `@derived(net + tax)` on the column. A
  number goes to the column itself only.
- Give an existing row a parent with `links(Assign, Case, Handler)` (the key must be
  `.optional()`), move it with `relinks`, drop it with `unlinks`. A use case states one of
  the three per key (`ConflictingLinks`).
- One step writes one row of an entity, one for each line of a `.many()`, every matching row of a
  parent with `.each`, or the rows that its keys name with `.role`. For both accounts of a transfer:
  `updates(Settle, Account).role(debit)` and `updates(Settle, Account).role(credit)`, with the same `.role` on
  each `sets` and `transitions` of that account. Without `.role` a line is of the use case's own row, such as the new
  price beside the old one. Two rows that no key joins need a use case each and a state between them.
- Cancel an order with all its lines in one call: `transitions(Cancel, Order.status, open -> cancelled)`,
  `transitions(Cancel, OrderLine.status, held -> released)` and `updates(Cancel, OrderLine).each(Order)`.
  Lines in another state stay as they are. A condition on a line must hold of each one the call would change. An
  amount of each line goes to a row they name with `updates(Post, Account)` and
  `sets(Post, Account.balance == Account.balance + Line.amount)`. Use it where the real code changes the
  rows in one transaction; where each line is handled by itself, give the use case one line and let the
  order wait until none is left (the example below). `UnsupportedEach` says what such a call cannot do.
- A use case that writes two entities joined only through a third it does not write draws
  `UnjoinedWrite`: also write the entity between, or mark a write `.apart()`.
- One call that creates a parent and a list of children (an order and its lines) is
  `creates(PlaceOrder, Order)` with `creates(PlaceOrder, OrderLine).many()`. Without `.many()` the model
  has orders of one line only, and a rule that a second line breaks reads `ok`. Both `creates` go
  in the same use case, or it is `UnsupportedMany`. `updates(PlaceOrder, Product)` beside it updates
  the product of each line.
- The total of those lines is `sets(PlaceOrder, Order.total == Order.total + OrderLine.amount)` with
  `total: Int @default(0)`. A condition of the same use case can limit it from above
  (`Order.total <= Customer.credit`); check a least total in the next use case.
- `drives(UC, E.col op rhs, true|false)` makes a comparison a Bool when the model does not
  track the values. Prefer Int columns and `sets(UC, E.col == N)` when the quantity matters.

## Example

```rdra
entity Order "Order" {
  id: Int @pk
  status: Enum(draft, submitted, fulfilled) @default(draft)
  submitted_at: DateTime @null
}

usecase CreateOrder "Create Order"
usecase SubmitOrder "Submit Order"
usecase FulfillOrder "Fulfill Order"

creates(CreateOrder, Order)
transitions(SubmitOrder, Order.status, draft -> submitted)
transitions(FulfillOrder, Order.status, submitted -> fulfilled)
sets(SubmitOrder, Order.submitted_at == present)
```

An event-started BUC, a timer, and a guard:

```rdra
event OrderSubmitted "Order Submitted"
raises(SubmitOrder, OrderSubmitted)
triggers(OrderSubmitted, BucFulfillment)

contains(BucFulfillment, PickOrder)
triggers(OrderSubmitted, PickOrder)

timer NightlyExpiry "Nightly expiry sweep"
triggers(NightlyExpiry, ExpireDrafts)

condition CardPayment "The order is paid by card"
holds(CardPayment, Payment.method == card)
applies_to(CardPayment, CapturePayment)
```

A message as an entity: the order and its message are one step, a failed send leaves the message
to send again, and the receiver takes each message once.

```rdra
entity Order "Order" {
  id: Int @pk
  status: Enum(placed, confirmed) @default(placed)
}

entity OrderMessage "Order message" {
  id: Int @pk
  status: Enum(pending, sent, handled) @default(pending)
  attempts: Int @default(0)
}

relate(OrderMessage, Order, 1:1)

buc BucOrder "Order"
timer Relay "Relay of messages"
usecase PlaceOrder "Place an order"
usecase SendMessage "Send the message"
usecase RecordFailure "Record a failed send"
usecase ConfirmOrder "Handle the message"
contains(BucOrder, PlaceOrder)
contains(BucOrder, SendMessage)
contains(BucOrder, RecordFailure)
contains(BucOrder, ConfirmOrder)
triggers(Relay, SendMessage)
triggers(Relay, RecordFailure)
triggers(Relay, ConfirmOrder)

creates(PlaceOrder, Order)
creates(PlaceOrder, OrderMessage)
transitions(SendMessage, OrderMessage.status, pending -> sent)
sets(RecordFailure, OrderMessage.attempts == OrderMessage.attempts + 1)
condition StillPending "The message is not sent yet"
holds(StillPending, OrderMessage.status == pending)
applies_to(StillPending, RecordFailure)
transitions(ConfirmOrder, OrderMessage.status, sent -> handled)
transitions(ConfirmOrder, Order.status, placed -> confirmed)
```

An order whose lines take stock, and a cancellation that gives it back a line at a time:

```rdra
entity Product "Product" {
  id: Int @pk
  stock: Int @default(3)
}

entity Order "Order" {
  id: Int @pk
  status: Enum(placed, cancelling, cancelled) @default(placed) @end(placed)
}

entity OrderLine "Order line" {
  id: Int @pk
  qty: Int @default(1)
  stock_state: Enum(taken, returned) @default(taken) @end(taken)
}

relate(OrderLine, Order, N:1)
relate(OrderLine, Product, N:1)

timer StockReturn "Return of stock"
usecase PlaceOrder "Place an order"
usecase CancelOrder "Cancel the order"
usecase ReturnStock "Return the stock of one line"
usecase FinishCancel "Finish the cancellation"
buc BucOrder "Order"
contains(BucOrder, PlaceOrder)
contains(BucOrder, CancelOrder)
contains(BucOrder, ReturnStock)
contains(BucOrder, FinishCancel)
actor Customer "Customer"
performs(Customer, PlaceOrder)
performs(Customer, CancelOrder)
triggers(StockReturn, ReturnStock)
triggers(StockReturn, FinishCancel)

creates(PlaceOrder, Order)
creates(PlaceOrder, OrderLine).many()
sets(PlaceOrder, Product.stock == Product.stock - OrderLine.qty)

transitions(CancelOrder, Order.status, placed -> cancelling)

transitions(ReturnStock, OrderLine.stock_state, taken -> returned)
sets(ReturnStock, Product.stock == Product.stock + OrderLine.qty)
condition OrderIsCancelling "The order is being cancelled"
holds(OrderIsCancelling, Order.status == cancelling)
applies_to(OrderIsCancelling, ReturnStock)

transitions(FinishCancel, Order.status, cancelling -> cancelled)
condition AllReturned "Every line gave its stock back"
holds(AllReturned, Order.status == cancelling).none(OrderLine.stock_state == taken)
applies_to(AllReturned, FinishCancel)

forbidden(Order, OrderLine, Order.status == cancelled, OrderLine.stock_state == taken).along(OrderLine, Order)

property CancelEnds "a cancellation ends"
  leads_to(Order.status == cancelling, Order.status == cancelled).fair(ReturnStock, FinishCancel)
```

A deadline that depends on a reason: the reason sets the deadline on the row it creates,
and the timer's use case waits for the clock. The clock counts marks, not days: pick marks
that keep the periods' order (60 days at 2, 90 at 3).

```rdra
variation ExtensionReason "Extension reason" {
  disaster_area "Disaster area (60 days)"
  expert_inquiry "Expert inquiry (90 days)"
}

entity Claim "Claim" {
  id: Int @pk
  period: Enum(running, extended, overdue) @default(running)
}

entity Extension "Extension" {
  id: Int @pk
  reason: ExtensionReason
  due_on: Date
}

relate(Extension, Claim, 1:1)

buc BucClaim "Claim"
usecase FileClaim "File a claim"
usecase ExtendPeriod "Extend the payment period"
usecase FlagOverdue "Flag the claim overdue"
contains(BucClaim, FileClaim)
contains(BucClaim, ExtendPeriod)
contains(BucClaim, FlagOverdue)

creates(FileClaim, Claim)
creates(ExtendPeriod, Extension)
updates(ExtendPeriod, Claim)
transitions(ExtendPeriod, Claim.period, running -> extended)

condition DisasterArea "A disaster-area survey"
holds(DisasterArea, Extension.reason == disaster_area)
condition ExpertInquiry "An expert inquiry"
holds(ExpertInquiry, Extension.reason == expert_inquiry)
sets(ExtendPeriod, Extension.due_on == 2).when(DisasterArea)
sets(ExtendPeriod, Extension.due_on == 3).when(ExpertInquiry)

timer PaymentDeadline "Payment deadline"
triggers(PaymentDeadline, FlagOverdue)
updates(FlagOverdue, Claim)
condition DeadlinePassed "The extended deadline has come"
holds(DeadlinePassed, Extension.due_on <= now)
transitions(FlagOverdue, Claim.period, extended -> overdue).when(DeadlinePassed)

forbidden(Claim, Extension, Claim.period == overdue, Extension.due_on > now).along(Extension, Claim).label("No claim is overdue before its deadline")
```

## Validate

<!-- stage-spec: review lifecycle -->
```sh
rdra-ish check src/
rdra-ish states src/ --entity Order
rdra-ish diagram src/ --kind state --format mermaid --buc BucOrder
rdra-ish diagram src/ --kind event --format mermaid
```
<!-- /stage-spec -->

`check` names what the lifecycle cannot do: `Witness_*` (a state nothing reaches),
`Deadlock_*` (an instance stuck at a state with a way out), `Runs_*` (a use case that never
runs), `Vacuous_*` (a rule that says nothing). Each points at the arm or use case at fault;
the fix is usually a missing `creates`, arm, or `sets`. Read them with
`../../rdra-ish-buc-analyze/references/state-patterns.md`.

## Done when

- Every state change names its use case; every raised event is consumed.
- An event-started BUC has `triggers(Event, Buc)`, and its entry use case is in that BUC.
- `check` reports no `Witness_*` or `Deadlock_*`, and each `Runs_*` is understood.

Next: `references/07-rules.md`, when reachable combinations need rules.
