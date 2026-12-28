# Service patterns

One small model for each pattern that services often use. Each stands alone, so do not `check`
this directory as one model. A model that needs several rows of an entity has a directory of its
own, with the counts in `rdra.toml`. The `// expect` header of a file has the flags to run
it with and the result ([sample expectations](../../docs/formal-verification.md#sample-expectations)).

```sh
rdra-ish check samples/patterns/saga.rdra
rdra-ish verify samples/patterns/saga.rdra
rdra-ish codegen samples/patterns/saga.rdra --lang rust
```

| Pattern | What keeps it right |
|---|---|
| [Approval by a quorum](./approval/approval.rdra) | `.at_least(2, ..)` on the approvals; `.none(Approval)` for one vote each; `Employee.id != Request.requester_id`, so nobody votes on their own request |
| [Capacity with a waitlist](./capacity_waitlist.rdra) | `Event.taken < Event.capacity` before each seat, and a promotion takes a seat as a registration does |
| [Circuit breaker](./circuit_breaker.rdra) | A failure count that opens the breaker, and `retry_at <= now` for the probe |
| [Document revisions](./document_versions.rdra) | `unique(Revision, document_id).where(status == published)`, and a condition that finds no published revision |
| [Event sourcing with a projection](./event_sourcing.rdra) | `next_seq` on the stream numbers the events, and `next_seq` on the projection applies them in order |
| [Fan-out and fan-in](./fan_in.rdra) | `creates(StartImport, Chunk).many()`, and an end that waits until no chunk is waiting |
| [Follow graph](./follow_graph.rdra) | `.none(Follow).same(follower_id, followee_id)`: one follow for each pair; and no `Block` with the two users the other way round |
| [Idempotency key](./idempotency_key.rdra) | A unique key stored before the work, and the answer stored with it in one step |
| [Job queue](./job_queue.rdra) | A lease with a time limit, `attempts < max_attempts`, and a state for jobs that failed for good |
| [Ledger transfer](./ledger.rdra) | A step for each account, a state that says which is done, and `balance - amount`, which has no value below 0 |
| [Likes](./likes.rdra) | `.none(Like.post_id == Post.id)`: no second like of one person for one post |
| [Lock with a fencing token](./lock_fencing.rdra) | A token that only grows, copied to the resource by each write |
| [One-time token](./one_time_token.rdra) | One live token for each user, `expires_at > now`, and a state that a used token does not leave |
| [Transactional outbox](./outbox.rdra) | The order and its message in one step, and a 1:1 inbox row, so a message sent twice is handled once |
| [Price history](./price_history.rdra) | `no_overlap(Price, valid_from, valid_to)` for each product, and a copy of the price on the sale |
| [Rate limit](./rate_limit.rdra) | `UsageWindow.used < ApiKey.quota`, across two entities |
| [Reservation with a time limit](./reservation_hold.rdra) | No other live hold on the seat, and a purchase only before `expires_at` |
| [Saga](./saga.rdra) | Compensations in reverse order, each waiting for the one before, and `leads_to` for "every trip ends" |
| [Recurring billing](./subscription_billing/subscription_billing.rdra) | One invoice for each period, and no renewal over an open invoice |
| [Multi-tenant workspace](./tenancy_rbac/tenancy_rbac.rdra) | `.at_least(2, Membership.role == owner)` before an owner leaves |
| [Direct upload](./upload.rdra) | A `@check` that an attachment has one of two parents, and a sweep for files nobody attached |
| [Webhook inbox](./webhook_inbox/webhook_inbox.rdra) | `InboxMessage.occurred_at > Subscription.last_event_at`, so an old event changes nothing |

## Ways to write what the language has no form for

- **A number for each new row.** `sets` cannot write a parent's column plus 1 to its child: two
  children of one step would get one number. Keep
  the next number on the parent, copy it to the child, and add 1 to it in the same step
  (`event_sourcing.rdra`, `subscription_billing/subscription_billing.rdra`).
- **Two rows of one entity in one step.** A step writes one row of an entity, or one for each line
  of a `.many()`. Give each row a step of its own and a state between them (`ledger.rdra`).
- **All the lines of an order at once, after it was placed.** `.many()` writes the rows a step
  creates, and no step changes every line that is there. Give the stock back a line at a time: the
  order waits in a state of its own until no line has stock to give back
  ([the model](../../skills/rdra-ish-write/references/06-lifecycle.md#example)).
- **No two rows with the same text.** Write `@unique` on the `String` column. `verify` keeps no
  text, so no condition can ask for it, and the database refuses the second row
  (`idempotency_key.rdra`).
- **An event that is handled a number of times, or until it succeeds.** An event that has happened
  stays so. Keep each message as a row with a state (`outbox.rdra`, `webhook_inbox/`).
