# Steps that change several rows of one entity

<!-- derived-from ../state-derivation.md#actions -->
<!-- constrained-by ../theory/z3.md#the-encoding -->
<!-- constrained-by ../language-reference.md#several-rows-in-one-call-many -->

Status (2027-01-02): every matching child (`.each`) is in `check` and `verify`, with the proof, TLC, and the Lean
model, and in the generated Rust, TypeScript and Go. Two rows by their role (`.role`) are in
`check`, `verify` and the generators too. The [decisions](#decisions) are the owner's.

## Problem

A use case works on one row of an entity. So a model cannot say that a cancelled order releases all
its lines, or that a transfer takes from one account and gives to another. It is split into one use
case per row, and the states between two rows break the rule that matters: "no line of a cancelled
order is held".

## Shapes

The evaluation behind this work counted 14 requirements that were bent or dropped. Classed by hand, they are:

| Shape | Example | Requirements | State |
|---|---|---|---|
| Every matching child of a row | Cancel an order and release all its lines | 5 | In `check`, `verify` and `codegen` |
| Two rows told apart by a role | Transfer, swap | 4 | In `check`, `verify` and `codegen` where a key names each row; a swap is not |
| A new row beside an old one | A new price ends the old one | 1 | In `check`, `verify` and `codegen`, as a row by its role |
| Several new rows under a row that exists | Allocate a line over lots | 4 | Out of scope: an extension of `creates(..).many()` |

## The step

`updates(Cancel, Line).each(Order)` is one atomic step on an order
and on **every** line of it that the use case's lines apply to.

1. **Matching.** A line matches where it belongs to the order and holds a `from` value of its
   `transitions`. The others are left alone. No match is a call too.
2. **Refusal.** Any other condition on a line is asked of each matching line. One that fails
   refuses the whole call.
3. **Shared rows.** Two lines may name one account. The step adds the sum of their amounts to it,
   once. Last-write-wins would lose an amount.
4. **Roles.** Two roles always bind two different rows. A transfer from an account to itself is refused.

## Representation

One action, with one effect for what it does to the matching rows: `Effect::Each`. The rows follow
from the call's own rows and the state before, so no param names them and the action has one
binding per order.

- **`matches`** reads a child row and the call's params on the state before.
- **`sets`** gives each matching row a fixed value, or the target of its transition.
- **`sums`** adds (or takes) the amounts of the matching rows to a row of the call, or to the row each
  of them names by a key.
- **A condition on a child** is a guard: every matching row meets it. So is "the row it names is there".
- **An after-assert** on the child asks its post of the rows that `matches` held of before the step
  (`AfterStep::of`).

Fairness needs nothing: one call is one action. The search, TLC, the symbolic engine and the
proof all read this one form. The proof has it for any number of rows: the successor of a column is
`ite(the row matches, new value, old value)`, and a row that amounts are added to holds some number no
less than before, the same one unless some matching row, a witness, names it.

Rejected:

- **An action for each number of rows** (the first prototype). It gave the right states and the wrong
  calls: `.fair(Cancel)` failed where a line is parked and taken back for ever, since no one variant
  stays enabled, and an after-assert on a cancel without lines read the lines of every order. The
  variants also grow as the Bell numbers.
- **A chain of one-row steps**, as `creates(..).many()` builds. It needs a state between two rows,
  which is the false violation this is for.

## Measured

`--no-prove` for the counts. "One by one" is the model as it has to be written today.

| Model | Rows | All at once | One by one |
|---|---|---|---|
| Cancel an order, release its lines | 2 | 35 states, ok | 65, violation |
| | 3 | 389, ok | 1,222, violation |
| | 4 | 6,559, ok | 34,373, violation |
| Post an entry: each line adds to its account | 2 | 141, ok | 281, violation |
| | 3 | 10,524, ok | 37,340, violation |
| | 4 | 1,841,655, ok | 10,655,477, without the rule on lines |
| `order_stock` with a cancel that returns every line | 2 | 107,575, ok | 251,251, violation |

Both prototypes give the "all at once" counts.

- **TLC** gives the same verdicts and counts for the first two models at two and three rows.
- **Fairness and after-asserts.** The models that failed on the first prototype pass, and a wrong
  after-assert is still found.
- **Proof.** "No held line of a cancelled order" and "no open line of a posted entry" are proved for
  any number of rows. A rule that only a third line breaks is not proved, and the search finds
  the break at three rows. `step_tv` checks these steps too, sums included.
- **Shared rows.** Two posted lines of 1 on one account give 2 in every state.
- **Totals lose their proof.** Of three rules on an account's balance, the one-by-one model proves
  two for any number of rows; this proves none and only searches them.
- **Time.** The entry model with the proof at two rows takes 4 s (24 s on the first prototype, 0.9 s one
  by one). Four rows, without the proof, take 5.5 s with the symbolic engine on, where the first gave no answer in 58 s.
  The times are of a loaded machine.

## What is left

- **Shapes refused today** (`UnsupportedEach`): a choice of each row's next state, a chosen value (`chooses`), a copy to
  the row, a calculated amount, a transition of the row a child names, a time that a rule compares with another, and a
  split use case.
- **Cones.** A rule on the order alone reads the lines too, though lines that only take fixed values cannot refuse a call.
- **Totals in the proof.** A rule on a sum of lines needs an argument of its own (the sum changes by
  what the matching lines add). Until then those rules stay searched only.
- **The semantic reference** (`semref/`) leaves the effect out, as it does `.many()`, so claim I1 has no second reading of it.

## The generated code

<!-- derived-from #representation -->
<!-- constrained-by ./codegen-skeletons.md#the-choices -->

Status: built. The names are those of Rust.

**One function for the whole call**, as the model has one step:

```rust
pub fn cancel_order(order: OrderOpen, order_line_rows: &[OrderLineRow])
    -> Result<CancelOrderResult, CancelOrderError>;

pub struct CancelOrderResult {
    pub order: OrderCancelled,
    pub order_expected: ExpectedSource,
    /// The lines the call changes, in the order given, each with the state it must still be in.
    pub order_line_rows: Vec<ChangedRow<OrderLineRow>>,
}
```

- The caller passes the lines as the store holds them, as it does for a condition over a list. The function picks those
  of the order that match, so no service repeats the condition, and a line of another order changes nothing.
- A matching line that fails a condition of the use case is `Rejected`, and nothing is written. No matching line is a success.
- An amount added to a row the lines name takes those rows as a list too (`account_rows: &[Account]`) and returns the changed ones.
- `execute_cancel_order(db, order)` loads, calls and stores in one transaction, as for any use case. It takes no line ids.

**The stores** have no new member. The lines are found by the parent's key, and `hold` on the parent keeps lines from
being added. Rows lock in one order in every call: the parent, then the lines by id, then the rows they name by id. The changed lines go back by
`update_many`, one statement, where the store has it, and by one `update` each where it does not.

**The traces** call it with two lines under one order, as they do for `.many()`: both match, one matches, none does, and one
fails a condition. So a service that changes the first line only fails.

**Left to the service**, with the reason in the header: an event whose handler runs on a line, since one call
would raise it once for each line; and a value the caller gives each line, which needs a list of its own. The Verus crate
covers no such call.

Rejected:

- **One function for the order and one for each line**, as `.many()` has. Each line would be right by itself and the call as a whole would be
  nobody's: which lines to pass, and that all of them are, would be the service's to get right.
- **Taking the ids of the lines from the caller.** A line left out breaks the rule the step is for.

## Order of work

<!-- derived-from #what-is-left -->

1. Done: a second prototype with one action, the two false violations gone, the same counts.
2. Done: every matching child, in `check` and `verify`, with the checks of the proof complete.
3. Done: the same in the three generators, the conformance traces and the property tests.
4. Done: rows by their role, and with them a new row beside an old one, in `check`, `verify` and the generators.
5. Left: two rows that no key joins.

## Decisions

The owner took the proposals on 2027-01-02:

1. **Syntax.** `updates(UC, Line).each(Order)`.
2. **Matching.** Rows that do not match are left alone.
3. **Shared rows.** Amounts of several lines into one row are added up.
4. **The same row in two roles.** Refused.
5. **Totals without a proof.** Accepted at first: such a rule is searched only.

And for two roles, the same day:

6. **Syntax.** `.role(name)`, the name of a `relate` key, on `updates`, `sets` and `transitions`:
   `updates(Ship, Lot).role(source)`. Two rows are compared through a column of the row that names both.
   Naming a row by its role (`source.on_hand`) compares them directly, but needs new rules for names.
7. **Scope.** First the rows that a key joins: a transfer, a new price. A swap and a promotion from a waiting
   list have no key between their two rows, and come after.
8. **A new row beside an old one.** A line without `.role` is about the new row: `creates(Change, Price)` beside
   `updates(Change, Price).role(replaces)`. An `updates` without `.role` beside it stays `ConflictingEffects`.

And for the generated code of two roles, the same day:

9. **Names.** The argument and the field of the result are the role (`debit`, `credit`), as the key columns are.
10. **Ids.** The transaction reads the id of a role's row from the row that names it, and does not take it. It takes the id
    of the old price, which no row names yet.
11. **Locks.** The row that names the others first, then those in the order of their ids.
12. **One row in both roles.** `NotEnabled`, and nothing is written.
