# Numbers a model names: which ones a run holds

<!-- constrained-by ../vision.md -->
<!-- constrained-by ../compatibility.md -->
<!-- derived-from ../state-derivation.md#constants-of-the-model -->
<!-- derived-from ../theory/z3.md#uniformity-in-the-bound -->

Status (2026-12-31): the set is in use and in no release yet.

- **Landed.** The constants of the model beside `0..5`, and [stages](#stages) A to D.
- **Open.** A study of freely chosen dates, which cost more states than the numbers do.

## Summary

A run explores `0..5` in a number column. A rule on `fee >= 500` says nothing there, so a column also
holds each constant the model writes to it or compares it with, and the numbers on either side:
499, 500 and 501. They are the numbers themselves. A counterexample shows 501, a sum means what it
says, and TLC and the generators can hold the same numbers.

The set is a sample. It is exact where a number is chosen, copied and compared with constants, since
every region between two constants then has a number in the set. It is not exact for sums, or for two
columns compared with each other past a constant. Three choices follow:

1. The columns that share constants are the ones a copy, a comparison, a sum or a `@derived` expression joins.
2. A rule that holds where the set lacks a number that may break it says so (`AtBound_<rule>`).
3. Each column holds its own numbers, so an unrelated entity cannot take any from it.

## What the set decides

| Use | Example | Decided |
|---|---|---|
| Threshold or equality on a chosen or copied number | `fee >= 500` | Exactly, at the printed instances |
| Threshold on a `@derived` column | `amount - used >= 500` | Where one operand can be the constant |
| Columns of one row in order past a constant | `second > 500, top > second` | Exactly, where each is written once |
| The same over several rows, or written again | each bid passes the last | Up to as many steps as there are numbers past the constant. `AtBound` |
| Written numbers, then added | `300 + 250` against 500 | Exactly, up to 64 such numbers; past them `AtBound` |
| Total of chosen numbers against a constant | `total >= 500` | A violation that one number can cause; not one that needs several |
| Count up to a constant | `tries >= 20` from 0 | Exactly, up to 64 steps. Past them not reached: a warning `at the bound`, but a false violation for `eventually` and `leads_to` |
| Numbers compared only with each other | `reserved <= on_hand` | In the small, `0..5` |

## The alternatives

| Option | Violations real | What an OK misses | Why not |
|---|---|---|---|
| **The constants and their neighbours** (chosen) | Yes, but for liveness | Some sums, and orders past a constant | |
| One number per region, by rank | No under `+`: 200 + 250 against 500 becomes 7 + 10 > 13 | Nothing without sums | False violations on any total |
| Scale to a small dense range | Yes | What lies between two multiples | One `+ 1`, or two constants with no common factor, bring the unit to 1 |
| Numbers left to z3 or intervals | Yes, with a model of the path | Least | `check` would need z3, and TLC, traces and generators still need numbers |
| Predicates on the guards | After refinement | Nothing | Each sum needs new predicates each round; a second semantics in every engine |
| The error it replaced | No verdict | | A model with a real threshold could not be checked |

## The representation

A state packs a few bits for each cell, so a cell holds the place of a number in a table and not the
number. The table is the `types.rs::Ints` in the column's `Domain`.

Joined columns have equal tables, since `build/constants.rs` hands each constant on until nothing
changes. So a copy moves the place as it is, and a sum lists places of one table. A comparison
reads each side through its own domain and needs no such fact. `TransitionSystem::joined_apart` looks for a
predicate over two columns with other tables, and builds with debug assertions stop at one.

At most 256 numbers fit a cell. Where the constants of a column and their neighbours pass that, the
column and the ones joined to it hold the constants alone, and a rule that reads one is `AtBound`.
Before stage C one table served the whole system, so 100 constants of one entity took the neighbours
from every other one.

The first design put the tables in the system and a group number in `Domain`. Equal tables in joined
columns made that unnecessary: the change is smaller, and no reader of a domain has to ask the system.

## Stages

| Stage | What | State |
|---|---|---|
| A | A `@derived` column hands its constants to its operands | Landed |
| B | A rule that holds over a gap is the warning `AtBound_<rule>`; exit 0, and `--deny-undecided` fails | Landed |
| C | A table for each column, equal in joined ones | Landed |
| D | Numbers for compared columns, and the ones the steps compute, below | Landed |

**Stage D.** Two additions to the set of a group of joined columns:

- **Order.** `d` numbers on each side of a constant in place of 1, where `d` is 1 plus the pairs of columns the
  model compares. Every comparison counts, whatever its operator: a rule is broken where its body is false, so
  `a <= b` needs an `a > b`. `d` comes from the model and not from the instances, so Lemma U keeps its form.
- **Sums.** What the `sets` of the model make of its `@default`s and written numbers. An addition starts from no
  number past the greatest constant, so the set is finite and does not depend on the order of the steps. A group that would
  take more than 64 takes none.

A chosen number starts no sum. It could be any number of the set, so a total of chosen numbers would
fill the set with sums of samples, and a rule on several of them would still need the sum of others.

The warning goes only where the run is known to have the numbers: for an order, where the columns are of one row and
each is written once; for a count, where every write is followed from its start and no result falls between
two numbers of the run.

**Cost.** Columns that are compared and also chosen cost the most: a model with two constants and one compared pair takes
10 values more in place of 6. On the largest model tried, `check` took 1.8 times the time and 1.2 times the memory, with the same findings.
