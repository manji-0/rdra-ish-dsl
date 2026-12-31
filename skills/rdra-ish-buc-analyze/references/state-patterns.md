# State Patterns and Lifecycle Findings

<!-- derived-from ../../../docs/state-derivation.md -->

`check` and `states` explore the model's transition system by breadth-first search, the
system `verify` explores at two instances. Each use case is one atomic action per
transaction group it writes; an entity no use case creates starts present. The state axes
are inline Enum, Bool, and `@null` columns, and Int and variation columns something names.
`check` tests every rule and `after(...).assert` against the reachable states, and checks
each state of each state model for a witness and a way out. Every result holds within the
`bounds:` line it starts with: one instance per entity, Int `0..5`. Analyze states once the
entity structure says which fields change.

## Commands

```sh
rdra-ish check src/
rdra-ish check src/ --entity <EntityId>
rdra-ish check src/ --actor <ActorId>
rdra-ish states src/ --entity <EntityId>
rdra-ish states src/ --format json --entity <EntityId>
rdra-ish states src/ --screen <ScreenId>
rdra-ish states src/ --screens --format json
rdra-ish diagram src/ --kind state --format mermaid --buc <BucId>
```

- `--entity` derives the entity's view and the rules that read it, each on its exact cone;
  its findings are decided.
- `--buc` drops the use cases outside the BUC; what they could reach or unblock is listed
  under `not checked:`.
- `--actor`, `--without-buc`, and `--without-usecase` assume the left-out use cases never
  run and still decide every finding: `--actor Staff` finds a state staff cannot leave by
  their own use cases.

## Reading `states`

```text
$ rdra-ish states ../rdra-ish-verify/samples/order.rdra
bounds: 1 instance per entity, Int 0..5; no state cap per cone; entities a check does not read are unbounded
Entity: Order (注文)
  axes: status[pending|paid|shipped|delivered|cancelled], delivered_at[null|present]

  STATUS     DELIVERED_AT  INITIAL  TERMINAL  VIA
  ─────────  ────────────  ───────  ────────  ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────
  pending    null          yes      no        BucOrderLifecycle/PlaceOrder
  paid       null          no       no        BucOrderLifecycle/CapturePay, BucOrderLifecycle/PlaceOrder
  cancelled  null          no       yes       BucOrderLifecycle/CancelOrder, BucOrderLifecycle/PlaceOrder
  shipped    null          no       no        BucOrderLifecycle/CapturePay, BucOrderLifecycle/PlaceOrder, BucOrderLifecycle/ShipOrder
  delivered  present       no       yes       BucOrderLifecycle/CapturePay, BucOrderLifecycle/DeliverOrder, BucOrderLifecycle/PlaceOrder, BucOrderLifecycle/ShipOrder

  reachable: 5 / bound: 10
```

`INITIAL`: a creating use case makes the pattern, or it starts a pre-existing entity.
`TERMINAL`: a use case deletes the row there, or nothing moves it. `VIA`: the
`BUC/use case` pairs on some path to it. A missing combination is a design question, not a
defect. `--format json` adds a shortest witness path per pattern.

## Screen states and actions

<!-- derived-from ../../../docs/cli-reference.md#screen-states-and-actions -->

`states --screen <ScreenId>` (repeatable) or `--screens` (every screen) projects the
lifecycle onto a screen. It answers what the screen can show and which of its actions a user
can take in each reachable state. It projects reachable states and verifies nothing: use
`check` for the model's rules.

- The screen shows the entities in its `shows` and `maps_field`. When neither names an
  entity, it shows the entities its bound use cases read or write, through an invoked API
  too. A use case is bound by `displays(UC, Screen)` or by `.via(UC)` on a navigation out of
  the screen.
- A pattern is one combination of the displayed state columns, the existence of each
  displayed row (`Entity.@exists` is `absent`, `present`, or `deleted`), and the run marks
  and tracked events the bound use cases read or write. Each screen is explored on its own,
  within the `bounds:` line.
- A bound use case is enabled in a pattern when it has a move in some reached state with
  that pattern. `active_steps` names the steps that move, one per step of a split use case.
  A read-only use case is enabled when an entity it reads is present, or when it reads no
  modeled entity.
- A disabled use case lists its blockers, the failed preconditions and guards in the first
  state that reached the pattern: `entity_absent` (entity), `target_bound_reached` (entity),
  `state_mismatch` (entity, column, expected, actual), `condition_failed` (condition, label,
  formula), `missing_trigger` (event), `in_flight_mark` (step, detail), or `guard_failed`
  (detail).
- Each pattern has a witness, a shortest path of use cases to its first state.
- A pattern is terminal when no state with it can leave by a transition or navigate to
  another screen. In a truncated result, a pattern without a way out is not proven
  terminal.

`--screen` and `--entity` are refused together. The BUC, actor, and `--without-*` scopes
apply. An unknown screen, or `--screens` on a model without screens, exits 1. Two rows of a
payment result screen, trimmed to the columns that change:

```text
  # | State | Initial | Terminal | Enabled | Blocked | Witness
  3 | Order.status=awaiting_capture, Payment.status=pending | false | false | AuthorizePayment [AuthorizePayment]; Capture [Capture]; RefundPayment [RefundPayment] |  | PlaceOrder -> InputPaymentInfo
  4 | Order.status=cancelled, Payment.status=pending | false | false | AuthorizePayment [AuthorizePayment]; RefundPayment [RefundPayment] | Capture [state_mismatch: Order.status is cancelled, expected awaiting_capture] | PlaceOrder -> InputPaymentInfo -> Cancel
```

Row 4 says `Capture` is blocked once the order is cancelled, and names the column and the
value that block it. Compare each blocked action with what the business expects the screen
to offer in that state.

| Format | Shape |
|---|---|
| `table` | The axes, then one row per pattern: enabled use cases with their steps, blocked use cases with their blockers, and the witness. |
| `csv` | One row per screen, pattern, and bound use case: `screen_id`, `screen_label`, `pattern_idx`, `usecase_id`, `state_summary`, `is_initial`, `is_terminal`, `enabled`, `active_steps`, `navigates_to`, `blocked_by`, `witness`. |
| `json` | `format` is "rdra-ish screen-states json 1", with `generator`, `model` (`inputs`, `hash`), `bounds`, `scope` (`null` when unscoped), and `screens` sorted by screen id. |

In JSON, each screen holds `screen_id`, `screen_label`, `entities`, `fields`, `navigations`,
`axes`, `states`, `truncated`, and `diagnostics`. Each state holds `idx`, `values` (keyed
`Entity.column`, `Entity.@exists`, `run_mark:<UseCase>:<step>`, or `event:<Event>`),
`is_initial`, `is_terminal`, `witness` (`start` and `steps`, as the entity view's witness),
and `actions`. Each action holds `usecase_id`, `usecase_label`, `actors`, `read_only`,
`enabled`, `active_steps`, `navigates_to`, and `blocked_by`, each blocker a `kind` with the
details listed above. The top-level `model.hash` matches `verify --format json`'s
`model.hash` and `codegen --format json`'s `model_hash`.

The exit code is 1 when an error finding is present, in every format. A capped run still
prints its partial report, marked `truncated`, with `StateCapReached`. A list of rows past
`--max-patterns` ends there with the warning `RowsCut`; the findings are whole.

## Reading findings

Each finding prints its name after the severity, then the sites involved:

```text
$ rdra-ish check ../rdra-ish-verify/samples/unwitnessed_state.rdra
bounds: 1 instance per entity, Int 0..5; no state cap per cone; entities a check does not read are unbounded
error[Witness_Order_status_refunded]: state Order.status = refunded has no reachability witness: no sequence of use cases from the start reaches it
  state model: Order.status, entered by Refund (shipped -> refunded)   ../rdra-ish-verify/samples/unwitnessed_state.rdra:31:1
error[Deadlock_Order_status_shipped]: deadlock: Order#1 stays at status = shipped forever, and shipped is not an end state
  leaves shipped: Refund (shipped -> refunded)   ../rdra-ish-verify/samples/unwitnessed_state.rdra:31:1
    guard: condition RefundWindow                ../rdra-ish-verify/samples/unwitnessed_state.rdra:36:1
...
warning[Runs_Refund]: use case Refund can never run: each of its guards holds in some reachable state, but never all of them in one
  declared: use case Refund   ../rdra-ish-verify/samples/unwitnessed_state.rdra:16:1
```

A broken rule prints as `error[<rule name>]` (`Forbidden_Order_0`, `Inv_Order_0`,
`MultiForbidden_Order_0`, `Quantifier_Cert_0`, `Unique_*`, `MinCard_*`, `DanglingKey_*`,
`Check_*`, `AfterAssert_<UC>_<n>`) with the rule's site and a counterexample: one
line per use case step with the rows it binds, and the values it changed.

| Finding | Meaning | Action |
|---|---|---|
| `error[Witness_<E>_<col>_<v>]` | No sequence of use cases reaches the state | Add the `creates`, arm, or condition that enters it, or drop the state |
| `error[Deadlock_<E>_<col>_<v>]` | An instance reaches a state with a way out and never leaves | Read `leaves` and `guard:`; fix the guard or add the use case. If staying is right, `@end(<v>)` on the column |
| `warning[Deadlock_...]: deadlock at the bound` | The way out needs a free slot of an entity it creates, or a number above the Int range | A free slot: check at two instances with `verify`. A number (a counter or `now` at the top): nothing to fix |
| `warning[Runs_<UC>]` | The use case never runs; `needs:` or `guard:` says why | Fix the guard or the missing row, or remove the use case |
| `warning[Vacuous_<rule>]` | The rule, `after`, or property holds and says nothing: no reachable state meets its premise | Fix a typo or a state no use case enters |
| `error[<rule>]` with a counterexample | A reachable state breaks the rule | Follow the steps: add the missing `sets` or arm, or fix the rule |
| `warning[UnreachableEnumVariant_...]` | A declared variant no state model holds and nothing reaches | Remove it, or add the arm |
| An Enum an actor merely picks reported unreachable | An attribute, not a lifecycle | Type it by a `variation` (`lint` `enum-attribute`) |
| `warning[UnjoinedWrite_<UC>_<A>_<B>]` | The use case writes two entities joined only through ones it does not write | Write the entity between, or mark a write `.apart()` |
| `UnbindableScope` | An `.along(...)` path no `relate` binds | Declare the `relate`, or drop `.along` |
| `AmbiguousOwnerLink` | Two keys join a pair that a rule, guard, or copy joins | Name one with `.role(role)` after that call |
| `UnbindableCondition` | A condition body applies to a use case that writes nothing | Apply it to a use case that writes |
| `UnboundCopySource` | A copy reads an entity the step binds to no row | Relate the target to the source, or copy where the source is written |
| `ContradictoryDrivenComparison` | A `drives` disagrees with the use case's Int `sets` | Fix the `sets` or drop the `drives` |
| `DoubleModeledEnum` | A use case that does not create the entity `sets` a column `transitions` drive | Use an arm |
| `UnwrittenConstrainedVar` (warning) | A rule reads a column no use case writes | Add the `sets`, or drop the rule |
| `NoCreationPath` (info) | No use case creates the entity, so it starts present | Add `creates` if that is wrong |
| `MinCardNeedsCreate` (info), `MinCardOfPreExistingParent` | A `1..*` parent is created, or starts, without a child | Create the child in the same transaction, or relax the card |
| `PreExistingChildOfCreatedParent` | A pre-existing child under a parent a use case creates | Add `creates` for the child, or `.optional()` |
| `lint` `multi-rule-unscoped`, `end-redundant` | A multi-entity rule with neither `.along` nor `.global()`; an `@end` value no arm leaves | Add the scope; drop the `@end` value |
| `RowsCut` | The list of rows ends early; the findings do not rest on it | Raise `--max-patterns` to list more |
| `StateCapReached` | The run stopped at a cap; no verdict on that cone is sound | Narrow with `--entity` or `--buc`, or raise `--max-states`. The message names the growing columns and use cases |
| `not checked:` | A scope or cap left findings undecided | Report them as not checked |

`check` evaluates no `property` and holds every rule at one instance: for both, use skill
`rdra-ish-verify` (`../../rdra-ish-verify/references/when-to-use.md`).
