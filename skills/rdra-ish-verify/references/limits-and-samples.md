# Limits and samples

<!-- derived-from ../../../docs/formal-verification.md -->

## What the bounds approximate

- **Bounds.** `InstanceCount` (default 2) and `IntRange` (default `0..5` and the constants of the model). An `ok` says
  nothing outside them. A deleted slot is never reused.
- **Int values.** Int, Money, Decimal, Date, and DateTime columns that something reads are
  variables over `0..5`. A column also takes each number the model compares it with or writes to it,
  and the ones beside it: `fee >= 500` adds 499, 500 and 501, so write the real number. A count that
  goes up by one does not reach it, and what waits for it is a warning `at the bound`: pass the
  `--int-range-max` it names. A literal below 0 is `IntLiteralOutOfBounds`, an error in `check` too.
- **`now`.** A global clock that ticks through `IntRange`. Nothing pins a column compared to
  `now`, so a missing deadline shows as a violation (`samples/now_coupon.rdra`).
- **Atomic use case.** A use case is one atomic step per transaction group it writes. One
  that writes through k APIs is k steps in `invokes` order, and other use cases can run
  between them (`samples/cross_order_payment_split.rdra`).
- **Event order.** `raises(UC, Ev)` then `triggers(Ev, UC2)`: `UC2` runs only on a row the
  raise marked. The mark is never cleared, so after the first raise `UC2` runs as often as
  its guards allow. Write `.counted(n)` on the trigger for once per raise. A timer, or an
  event an external system raises, orders nothing.
- **Keys.** A 1:1 key (`Unique_<Child>_<role>`), a `@unique` set, and a `@pk` over foreign
  key, Enum, Bool, or variation columns (both `Unique_<E>_<cols>`) break only with two rows. A
  number counts in a `@pk` only where every creating use case sets it to a literal, and in a
  `@unique` set only where each sets it or it has a `@default`. Sets with any other number or a
  `String`, the `@pk` of an entity no use case creates, and a `@unique` set no use case writes
  there are not checked: `verify` lists them under `left to the database:`. A set with a
  `@generated` column, or one each creating use case `chooses`, is taken as unique. On a
  `@soft_delete` entity a `@unique` set holds among live rows. `1..*:1` is `MinCard_*`, `0..n:1` is `MaxCard_*`, and a delete under a key
  with no `.on_delete` is guarded by `DanglingKey_*`. `cascade`, `set_null`, and
  `set_default` deletes are not run yet: the children stay, unchecked.
- **Null.** A `@null` column adds `null` to its values. See
  `references/dsl-surface.md` ("Null values").
- **Fairness.** `WF_vars(Next)` is fairness on the whole step relation, so another
  instance's loop satisfies it. `.fair(UC, ...)` adds weak fairness per instance; there is
  no strong fairness.
- **Cones.** Each check runs on its cone of influence. A temporal property runs on the
  whole model only when its cone does not decide it, within `--temporal-budget` (300 s).
  A large model's whole-model run can end `not decided`.
- **Deadlocks under TLC.** TLC's own `CHECK_DEADLOCK` stays off. The `StateModel_<E>` specs
  of `export --kind tla` find witnesses with TLC alone, but a TLC pass on their `Deadlock_`
  invariants is no proof; `check` or `verify` decides deadlocks.
- **Engines.** `verify --with-tlc` runs TLC beside the native checker on every check and
  fails on a disagreement.

## Bundled samples

Each file under `samples/` is standalone: check one at a time. In the `rdra-ish-dsl`
repository, `samples/formal-verification/` and `samples/formal-verification-fail/` are
symlinks to them. A sample that does not pass states its expected result in `// expect`
lines at the top (`// expect verify: fail Forbidden_Order_0`): the exit status and the
exact set of error names. The repository's `scripts/verify-samples.sh` checks every one.

| Skill path | `check` | `verify` | Focus |
|---|---|---|---|
| `samples/order.rdra` | ok | ok | Lifecycle + `after.assert` + `leads_to` / `eventually` |
| `samples/int_stock.rdra` | ok | ok | Int arithmetic invariant / property |
| `samples/order_stock.rdra` | ok | ok | `creates(..).many()`, each line taking its quantity from the stock of its own product |
| `samples/now_coupon.rdra` | fail `Forbidden_Coupon_0` | fail, on the same names | `now` and `Tick`; no action pins `expired_at` |
| `samples/cross_order_payment.rdra` | ok | ok | Multi-instance + `.along` (Pay is one atomic action; Cancel deletes the pending Payment) |
| `samples/cross_order_payment_split.rdra` | fail `MultiForbidden_Order_0` | fail, on the same names | Pay through two APIs is two actions in `invokes` order, the capture first, so Cancel runs between them |
| `samples/split_run_order.rdra` | ok | ok | OpenSettlement through two APIs is one run: the settlement is created once, under the claim the first step moved, and `.fair(OpenSettlement, ..)` finishes a started run |
| `samples/quantifier_none.rdra` | fail `Quantifier_Cert_0` | fail, on the same names | `invariant(...).when(...).none(...)` (Revoke while an Assign stays active) |
| `samples/quantifier_guard.rdra` | ok | ok | `holds(..).none(..)` guard on Revoke; the `.none(...)` rule holds |
| `samples/untriggered_sets.rdra` | fail `Forbidden_Order_0` | fail, on the same names | `sets` from a use case that drives no transition, next to `transitions` |
| `samples/after_assert_unmet.rdra` | fail `AfterAssert_DeliverOrder_0` | fail, on the same names | `after(UC).assert` whose postcondition the use case does not set |
| `samples/temporal_fair.rdra` | ok | fail `GrantEndsUnfair` | The same `leads_to` with and without `.fair(Register, Dismiss)`: another application amending forever breaks the unfair one only |
| `samples/order_stability.rdra` | ok | fail `CancelledStaysCancelled`, `AmountKeptOnceDecided` and `ShippedAfterInvoiced` | `stable`, `unchanged(..).when(..)` and `precedes`, each decided on its cone |
| `samples/temporal_along.rdra` | ok | fail `CapturedPaidAnyOrder` | The same `always` over a Payment and an Order with and without `.along(Payment, Order)`: only the unscoped one fails |
| `samples/temporal_unmet.rdra` | ok | fail `NeverShipped` and `PendingLeadsToDelivered` | An `always` and a `leads_to` that both fail; the `leads_to` lasso loops back |
| `samples/unwitnessed_state.rdra` | fail `Witness_Order_status_refunded Deadlock_Order_status_shipped` | fail, on the same names | A `transitions` endpoint no use case reaches, and a shipped Order whose only way out is Refund; Refund warns `Runs_Refund` |
| `samples/deadlock.rdra` | fail `Deadlock_Order_status_paid` | fail, on the same name | A way out that never opens: Ship's condition holds only while `pending`; Ship warns `Runs_Ship` |
| `samples/can_reach_unmet.rdra` | ok | fail `OrderCanFinish` | No deadlock, but an Order moves between `pending` and `on_hold` forever; `can_reach` fails with the states it is confined to |
| `samples/can_reach_met.rdra` | ok | ok | The same model with Restock: every reachable state can still finish |
| `samples/event_order.rdra` | ok | ok | `triggers(EvOrderExecuted, IssueCert)` runs IssueCert only after the event, so its `after` assertion holds |
| `samples/partial_scope.rdra` | fail `DerivedColumnRead_Audit_score` | fails before any cone; `--entity Order` passes | Audit's `forbidden` reads a `@derived` column worked out from a key; `--entity Order` defers it under `not checked:` |
| `samples/one_to_one_shared.rdra` | ok | fail `Unique_Shipment_Order` | Two use cases link two Shipments to one Order; one instance cannot show it |
| `samples/none_any_child.rdra` | ok | ok | `.none(Invoice)` on Issue says "no invoice yet" and reads the link only; `Unique_Invoice_Order` holds |
| `samples/none_any_child_bypassed.rdra` | ok | fail `Unique_Invoice_Order` | Reissue creates a second Invoice under a closed Order without the guard |
| `samples/retire_room_soft_delete.rdra` | fail `MultiForbidden_Booking_0` | fail, on the same names | Soft delete where the row should go: nothing makes RetireRoom wait for the confirmed bookings; the header gives the guard that does |
| `samples/retire_room_hard_delete.rdra` | ok | ok | The same model with a hard delete, which the key holds back while a booking names the room |
| `samples/cancel_trial_hard_delete.rdra` | ok | fail `Quantifier_Member_0` | Hard delete where the row was the only record: the cancelled trial is gone, so the member starts another and gets a second welcome credit |
| `samples/cancel_trial_soft_delete.rdra` | ok | ok | The same model with a soft delete: `.none(Trial)` counts the marked row |
| `samples/min_card_unmet.rdra` | fail `MinCard_OrderLine_Order` | fail, on the same names | `1..*:1`; Place creates an Order without a line |
| `samples/min_card_met.rdra` | ok | ok | Place creates the Order and its first line in one transaction; `check` warns that AddLine never runs at one instance, `verify` runs it |
| `samples/check_unmet.rdra` | fail `Check_CartLine_qty_0` | fail, on the same names | `@check(qty >= 1)`; ClearQty sets `qty` to 0 |
| `samples/check_met.rdra` | ok | ok | The same check kept by every use case; a `forbidden` reads a Bool `@derived` column |
| `samples/refines_order.rdra` | ok | ok | The use-case level of an order: Place, Pay and Confirm are one step each, and a draft order is never paid |
| `samples/refines_order_protocol.rdra` | ok | ok | Its request/ack protocol; `rdra-ish refines` passes on it and transfers the use-case level's rule and `after` (`references/refines.md`); `verify` leaves its own copy of that rule and of `PlacedConfirmed` to the refinement (`transferred: ...: ok (by refinement: ...)`) |
| `samples/refines_order_overlay.rdra` | ok | ok | The same protocol written as an overlay (`overlays("refines_order.rdra")`, `references/refines.md`): only the `request` column, the sends and the receives, and which use cases they implement; the tool elaborates the whole model, and `rdra-ish refines` gives the verdict of `refines_order_protocol.rdra` |
| `samples/refines_order_retry.rdra` | ok at `--instances PayRequest=3` | ok at `--instances PayRequest=6` | Pay as request rows over `refines_order.rdra`, with `.retries(2)`: up to three requests per order, a client timeout, and a duplicate answered without paying; `rdra-ish refines` checks the derived variant and transfers `PlacedConfirmed` and `OrderConfirmed` |
| `samples/fail/order.rdra` | fail `Inv_Order_0` | fail, on the same names | DeliverOrder never sets `delivered_at` |

`docs/formal-verification.md` in the repository holds the full mapping tables.
