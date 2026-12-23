# The native verifier

<!-- constrained-by ./semantics.md -->
<!-- derived-from ./claims.md#c-the-native-verifier -->

This document states how rdra-ish's native verifier decides a check on a graph that its
breadth-first search (BFS) explored, or on the reachable set its symbolic engine computed, and
on what evidence each step rests. It owns rows N1 to N18 and N21 to N24 of the [claims inventory](./claims.md#c-the-native-verifier) and uses the notation
of [semantics.md](./semantics.md) (D1 to D25) without redefining it. `T` is the system the
build returns; that it is `T_β(M)` (D13) is claim [I1](./claims.md#0-the-build), not a step
of any proof here.

This document describes main at `fe4f154c`. In code citations,
paths are relative to `crates/rdra-ish-core/src/lifecycle/`
unless they start with `cli/` (`crates/rdra-ish-cli/`) or name the crate root (`core-root/`,
for `crates/rdra-ish-core/src/`); a path that starts with `proofs/` is from the repository
root. Test marks, such as "(main only)" and "(release jobs)", are those of the
[claims inventory](./claims.md#how-to-read-a-row).

---

## Scope and terms

<!-- derived-from ../design/native-temporal-verification.md#one-graph-three-kinds-of-question -->

The native verifier is the BFS of `explore/` together with the readers that decide checks
on the graph it stores, and the symbolic engine of `symbolic/` with the readers that decide
checks on its set ([Cones decided from a symbolic set](#cones-decided-from-a-symbolic-set)).
It decides every check `verify`, `check` and `states` print except `proved`, a cone line
`decided by proof` (claim B16, a z3 proof read once BFS stopped), the TLC side of `--with-tlc`, and a check `verify` leaves to a refinement (`transferred:`, N19), which
neither engine runs. Except in that section, a run is a BFS run. Which system it explores (a cone, a reduced
cone, a quotient by slot permutations) is theme (a); this document takes the explored
system `T` as given and asks what the readers decide about `T`.

Terms used below:

- A **run** is one BFS of a system `T` (`ComponentRun`, built by
  `TransitionSystem::bfs_on` in `explore/mod.rs`). It stores a **graph** `G = (S_G, E_G)`:
  the admitted states numbered `0, 1, …` in admission order, and one **edge**
  `(from, to, binding)` per move read, self-loops included. A run that stops once every
  check has failed (`Caps::stop_when_all_violated`, a safety cone run alone) keeps a parent
  per state and no edge list; what is said of `E_G` below is about a run that keeps one.
- `idx(s)` is the number of state `s`; **BFS order** is the order of `idx`.
- A run is **complete** when no cap stopped it (`ComponentRun::complete`), else
  **stopped**. Stops: the state cap, the memory limit, the time budget, the pattern cap
  (views, and the screen projection of `states --screen`, `TransitionSystem::run_projecting`), and, for a safety cone run with `Caps::until_all_violated`, the point where
  every check it evaluates has failed.
- `expanded(G)` is `|S_G|` on a complete graph and, on a stopped one, the source of the last
  recorded edge (`ComponentRun::expanded`). States below it had every move recorded.
- A **shortest trace** to a state or step is a finite trace (D14) of least length among
  those that end there.

## Explicit-state exploration

<!-- derived-from ../design/native-temporal-verification.md#one-graph-three-kinds-of-question -->

**N1 (BFS).** If a run of `T` is complete, then `S_G = Reach(T)`, every step `s → s'` of
`T` with `s ∈ Reach(T)` is an edge of `G` (one per binding and fork that produces it), and
for each non-initial state the parent edge (`ComponentRun::parent`) lies on a shortest trace to it.

*Algorithm.* `Bfs::go` admits the initial states (`TransitionSystem::initial_states`, D4)
in the order that function lists them. `Bfs::explore` then reads the states in admission
order; for each it computes the moves (`TransitionSystem::moves_cached_into`, which lists what
`moves_into` lists, D6 to D8, taking an action's moves from the step cache below) and, in
move order, resolves each successor against the store (`Bfs::resolve`): a known state gets
its number, an unknown one is admitted with the current state and the move's binding as its
parent (`Bfs::admit_packed`). Every move becomes an edge (`Bfs::push`), on a run that keeps its edges.

*Proof sketch.* Admission order is the queue order of textbook BFS, so the depth of the
admitted states is non-decreasing in `idx`, and the first edge that reaches a state comes
from a state of least depth among its predecessors; the parent chain therefore has the
state's depth as its length. Every reachable state is admitted because each admitted state
is expanded before a complete run ends and `moves_into` lists every successor. The one
step this sketch does not derive is that `moves_into` enumerates exactly the successors of
D13 (every admissible binding of D7, every fork of D8); that is evidenced differentially
(TLC on the same cone, `cli/tests/engine_equivalence.rs::a_bfs_and_tlc_reach_the_same_states_and_verdicts`,
which runs in the release jobs only and needs TLC; marks as in
[claims.md](./claims.md#how-to-read-a-row))
and by the twins `Twin::EnableMask` and `Twin::EachEnabled` (`explore/moves/reference.rs`):
the first compares the enumeration whose param masks every action of a state shares
(`each_masked`) with the one that computes each action's masks alone (`each_planned`),
the second that one with a filter over all bindings, and the twin `Twin::Fork`
(`explore/successor/reference.rs`), which compares the forks made in place with every
combination built apart. The BFS takes an action's moves from a state from its step cache
(`explore/step_cache.rs`) when the cache holds them for the bytes of the cells the
action reads (`step_reads`, `Plan::reads`), compared in full: the moves of an action are a
function of those bytes, since every guard reads only the vars `pred_reads` returns (the
read-locality harnesses of `cone.rs`), an effect only its transition's var or the clock, and
the bindings only the existence of the params' entities; the cache holds each move as its
params and the cells its successor writes, with their values, logged as `Successor` writes
them. The twin `Twin::StepCache` (`explore/step_cache/reference.rs`) recomputes every hit
uncached and compares the moves in order. In every build, under `verify`, a complete run a safety cone's verdict is read from
(`cli/src/verify/bfs.rs::BfsCone::of`: the cone's run or the run of its value-classes rewrite), of at
most 2^20 states and 2^24 moves and with no violation that failed to lift (a `LiftFault`,
already a tool error), is checked once more after it ends
(`explore/closure.rs::ComponentRun::closure`, `CLOSURE_STATES`, `CLOSURE_MOVES`): the check
recomputes each stored state's successors from the stored states alone, never from a cache and,
on an unreduced system, from D13's definition (the bindings `bindings` lists, walked on
each parameter's `candidate_slots`, `pre_guards_hold`, `successors`)
rather than the guard plans; an initial state or a successor the run does not hold, or a state
stored twice, is `error[ClosureFault]`, a tool error. It reads no run up to symmetry, no
cone decided from a symbolic set, and no other run: not the runs of a cone's havoc systems
under `--havoc-split`, the rounds of `targets.rs::recheck_on`,
a run made for a property, or the bound escalation's runs. Two further premises are not part of
this sketch: that the built `T` is `T_β(M)` of D13 (claim I1), and that the edge list reads
back the edges it recorded (every edge number is held in as many bits as it needs,
`explore/edges.rs::EdgeNums`, [The state store and its encoding](#the-state-store-and-its-encoding)).

## The state store and its encoding

<!-- derived-from ../design/native-bfs-parallel.md#the-shared-table -->

A state of `T` is a byte per cell (`expr.rs::State`), one cell per slot of each variable of
D2. The store keeps it packed: each cell in `ceil(log2 |Domain|)` bits, cells end to end,
the total rounded up to bytes (`explore/packing.rs::Packing::of`). States are found by
their packed bytes in a hash table (`explore/arena.rs::Seen`) under the FxHash-style
multiply-rotate hash of `core-root/fasthash.rs` with a fixed seed (`explore/arena.rs::hash`).

**N2 (Store).** Suppose (i) every domain has at most 256 values, so that each value of
`T_β(M)` is a distinct byte and fits its cell (`explore/packing.rs::bits_for` caps a cell at 8
bits), and (ii) every cell starts at a bit offset that `Packing` holds exactly
(`explore/packing.rs::offsets`, a `u32` per cell). Then on states whose cells hold values
inside their domains, packing is injective and unpacking inverts it; the patch path
(`Packing::patch`, which writes only the cells a move changed into the source's packed row)
equals packing the successor, and `Packing::cell` reads the cell back; the arena, segment and
table read back what they stored.

Both preconditions are enforced by the build. (i): a column whose domain has more than 256
values is the build error `DomainTooLarge` and gets no variable (`build/vars.rs`), so no value
past a byte exists. `types.rs::Domain::of_number` returns `None` past a byte (`u8::try_from`)
instead of wrapping, and `Domain::of_variant` goes through `Value::at`, which panics rather
than wrap. Without this check a nullable Int-typed column (Int, Money, Decimal, Date, DateTime) read or written as a number at `m = 255` (257 values) or an Enum
column with 256 values and `@null`, or with 257 or more values, would wrap a value onto
another, often onto `Value::NULL`; the built `T` would then depart from `T_β(M)` (claim I1),
and every engine, every replay against `T`, and the store's own checks would inherit the
fault. (ii): `build/mod.rs` sums the packed bits of the whole system in a `u64`
(`explore/packing.rs::packed_bits`) and stops with the build error `StateTooWide` past
`MOST_PACKED_BITS = u32::MAX`, so every offset of a cone, a restriction of that system, fits
the `u32`. For a system the build does not make directly (a reduced cone, which holds
representatives and fold bits, or the extended sub-lifecycle of a reduction), the guard is the
checked add of `offsets`, which panics past `u32::MAX` bits rather than wrap; this document
does not show that those systems stay within the whole system's width. Every claim below that
reads a stored state ("by N1", "by N2") holds under both preconditions.

The offsets matter because `pack_into` and `unpack_into` count offsets as they go, while
`Packing::patch` and `Packing::cell` read the stored offsets. On a plain run every successor
takes the patch path (`explore/probe.rs::Probes::read`); on a run up to symmetry the successor is the
canonical form packed whole (`States::pack_into`), and `Packing::cell` serves the deadlock
readers (`States::column`, which `findings.rs::first_stuck` reads, and `explore/orbit/findings.rs`). An offset that did not hold its cell
would merge distinct successors and unpack stored rows to states `T` does not have, which
would reach every verdict and warning that reads the store.

An edge number is not narrowed at all. The edge numbers a run keeps (`EdgeList::first`, the
parent edges, the orbit self-edges) are `explore/edges.rs::EdgeNums`: each a `u32` until one
passes `u32::MAX`, then every one a `u64`, so a run below 2^32 edges keeps four bytes per
number and one past it goes on. The readers that build an adjacency list over the edges, or
over the pairs of a state and a binding they move between, hold its starts in
`offsets.rs::Offsets`, which widens the same way, and read an edge by its `usize` index. A
wrapped index in `EdgeList::first` would attribute edges to the wrong sources, and liveness,
`can_reach` and deadlocks would read a graph that is not `G`; a count of edges or of pair
moves that is still a `u32`, such as a state's degree, panics rather than wraps, since every
build has overflow checks. A run also stops, as at the state
cap, before it numbers a state `u32::MAX`, the marker of an unresolved move and of an
unnumbered component (`Bfs::admit_packed`, `MOST_STATES`).

*Evidence.* Kani proves the round trip, the patch path, that the arena and the segments
read back what was pushed, and the table's tag match and growth rule, on small widths (4 or 11
cells, widths up to 8 bits; the harnesses are listed in row N2). For the shared table
(`explore/table.rs`, the one a run whose workers probe keeps) Kani also proves insert and
look-up: up to 4 indices under any hashes, equal hashes and tags included, through the two
growths on the way, are each found under their hash in the current table and in every
generation made current after them, and in a table of two groups up to 9 indices are found
past a full group. hashbrown's table, the one release builds keep (`Index::Local`), has no
harness. Every growth of either table, in every build, holds the table it built to the
indices it was to refile (`explore/table.rs::check_grown`, called from `Writer::insert` and
`explore/arena.rs::grown_in_store_order`): it must hold `len` indices summing to that of `0..len`, so
a growth that leaves an index out stops the run as a tool error there, unless it also files
others twice with the same count and sum. It is one pass over buckets the
growth has just written. A debug or `shadow` build also holds the table to its store once a run's
last state is admitted (`Seen::check_rows`): each stored row is found, under the hash of its
packed bytes, at its own index. A lost row is found nowhere, and a state stored twice, which is
what a look-up that misses a row the table holds gives, is found at its first copy's index.
Release builds skip it. So in a release build a look-up that misses
a row the table holds is caught at run time only on the runs N1's closure check reads, as a
state stored twice. Kani covers it for the shared table,
and `Twin::Seen` and `check_rows` cover both tables in CI's runs.
`explore/tests.rs::a_lost_or_missed_row_of_the_state_table_stops_the_run` plants a growth
that loses a row and a look-up that once misses one, on both tables, and each is caught. Neither
fault skips a state: a state the table does not find is stored again and explored again, so the
run does more work and counts a state twice, but it reaches every state. The table lookup compares whole packed rows
(`Seen::find_hashed`), so a hash collision costs time and never merges two states; the hash's
quality does not bear on correctness. The seed is fixed and no table is iterated into the
output (`core-root/fasthash.rs` states the rule for `FastMap`), so the hash does not bear on determinism
either. `Packing::pack` panics when a value does not fit its bits, in release builds too; that
check cannot catch a value wrapped to a byte before it reaches the store, which is what (i)
prevents. The shadow twins check the store against a reference: `Twin::Packed` compares
`States::patch` with a whole pack and `States::cell` with the unpacked row
(`explore/arena.rs`) on every read, and `Twin::Seen` keys its reference table on unpacked
states (`core-root/shadow.rs` gives neither a cap); `shadow` builds run only in tests and CI.
The bounds are pinned by tests, not by Kani:

- Wide states. `cli/tests/verify_cli.rs::a_state_past_bit_65535_keeps_its_verdicts` (main
  only) runs the fixtures `cli/tests/fixtures/wide_state/` at
  `--instance-count 255 --int-range-max 255`: one entity `Row` with 34 `Int @default(0)`
  columns, a cone state of 255 × (34 × 8 + 2) = 69,870 bits, with cells past bit 65,535. One
  model has two creating use cases that differ only in `c32` and a `forbidden` over every
  column, and must give `counterexample`; the other has one creating use case and must give
  `ok`. The test asserts the verdicts it states at 255 instances only.
  `explore/packing.rs::tests::a_state_past_bit_65535_packs_patches_and_reads_back` checks the patch, the
  unpack and `Packing::cell` on either side of the first cell past bit 65,535.
  `build/mod.rs::width_tests::a_state_past_the_packed_width_is_a_build_error` checks the
  threshold function `too_wide` one bit past a width and at `MOST_PACKED_BITS`, and that the
  wide model builds without `StateTooWide`.
- Wide domains. The engine-corpus cases `width_nullable_int_top` (the top value of a nullable Int
  column, one value past a byte) and `width_nullable_enum_256`,
  `cli/tests/check_cli.rs::an_enum_column_takes_no_more_values_than_a_state_holds`, and the
  reference interpreter's `tests/reference/mod.rs::a_value_past_a_byte_is_not_wrapped`,
  which decodes each native state through `Domain`'s documented encoding rather than the
  builder's tables.
- Edge numbers. `explore/edges.rs::tests::edge_numbers_past_u32_widen_and_read_back` (main only),
  `offsets.rs::tests::starts_past_u32_widen`, and the core tests under the `wide-edges`
  feature, which the `check` job's `wide-edges` step runs on main only, holding every edge
  number and start as a `u64` from the first.

## Memory accounting and the stop rule

<!-- derived-from ../formal-verification.md#memory-state-caps-and-threads -->
<!-- derived-from ../design/native-bfs-parallel.md#the-memory-pool -->

**N3 (Charge).** Before each admission `Bfs::admit_packed` computes the bytes the store
would hold with one more state (`Bfs::bytes_with_one_more`) from the lengths and capacities
of the run's own collections, and asks the run's `core-root/memory.rs::Charge` to cover
them; a refusal stops the run before the state is stored. The count is
`kept_with(1) + Seen::bytes_with(1)` (`explore/store.rs`): the states, the steps (parents
and edges), the orbit self-edges and permutations, the bindings' bytes, and the layers,
each from its length and capacity, plus the table. It is a function of the
sequence of admissions and edges alone (`explore/store.rs` models it as `store_bytes`), so
for a fixed sequence it is the same on every machine and thread count. Kani proves
`store_bytes` never overflows; that each of its terms but the words of packed targets, which the harness's comment argues, only grows, from which `store_bytes`,
a saturating sum of products of those terms, all at least 0, does too (the harness
`store_bytes_only_grows` does not call `store_bytes` itself); and that without the lists of
segments, on a run of at most `u32::MAX` edges, the state part is, factor by factor, and the edge part, as a whole, at most its counterpart in a simpler model
(that the saturating sum of the parts is then at most the model's is read from the code, not proved by Kani)
that charges an 8-byte parent per state and a 12-byte edge in doubling `Vec`s (past that the
first-edge index and the parent edge are 8 bytes each, `explore/edges.rs::EdgeNums`; the lists, 24 bytes
a slot past `2 * SEG` rows, can make it count more at a power of two, as
`state_bytes_are_at_most_the_model_before`'s comment says, and so can targets of 33 bits,
which only a run of more than 2^31 states has);
the unit
test `store_bytes_models_the_store_a_run_counts` (main only) holds the model above what a run counts.
A run's charge covers its state store only. Three things beside it take from the same pool:
the symbolic engine's structures (N23), the quotient cache's entries and held runs of `S`
(`reduce/cache.rs`, charged to the pool's root until the cache is dropped), and what the deadlock check holds over a finished
graph, its predecessor lists and the columns it reads beside them
(`explore/graph.rs::Graph::hold`), which it takes only when the pool has that much left and
gives back when the check ends; with less left it reads the run's own moves and takes nothing
(N14). `Graph::hold` goes through `Charge::hold`, which leaves what `core-root/memory.rs::watch`
sees alone, so it changes neither a run's peak nor whether a run counts as crowded (N4). The
other passes over a finished graph (liveness, `can_reach`, the partition of a reduction's
explicit run of S), the closure check's copy of the stored states (up to 2^20 of them, unpacked, and a hash set) and the workers' scratch are outside the pool. The step cache (`explore/step_cache.rs`) is such scratch:
one per expanding thread and run, at most 24 KiB per action (`SETS` × `WAYS` entries of 48
bytes) and `BUDGET` = 16 MiB of moves, dropped with the run. It stays uncharged because its
contents depend on which chunks a thread expanded, so charging it would make the stop a
function of the thread count and the schedule, not of the admissions alone.

**N15 (Stops give `not decided`).** On a stopped graph no reader prints `ok`: the run's
result is `not decided` unless a violation was found in the part explored (a proof, B16, at the memory limit or at the caps of `targets.rs::TransitionSystem::run_after_engine`, the run up to symmetry under `--symmetry always`, A18, or the value classes, A31, may still decide the cone, and its line then says
which; a cone whose explicit run the caps of `targets.rs::guard_capped` stopped, after the symbolic engine's cost guard, is decided from the engine's set without the guard, N22, and its line reads as a complete run's), and a counterexample found there is one of `T`.

*Proof sketch.* Every reader below returns `Undecided` (or `NotDecided`, or leaves the
finding open) on a stopped graph unless it found a violation in the part explored: N5 and the
`after` check by their code paths, N6 and N7 by
`explore/properties.rs::ComponentRun::decide_property`, which returns `Undecided` when it found
no violation and the run is not complete, N8 by the `complete` guard of `answer_targets`, N14 by
`Progress::NotDecided`, N9 by N10. The CLI maps that to `not decided`
(`cli/src/verify/end.rs::End::result`: with no failure and no tool error, a capped,
undecided or denied-unproved finding, or a lemma no cone checked and the proof left unproved,
makes the result `RunResult::NotDecided`). A stopped
run's safety counterexamples are paths of `G`, hence traces of `T`, and its liveness
counterexamples are those of `T` by N10. ∎ The step not derived is that every reader takes
one of those paths, which is read from the code. The time budget (`Caps::deadline`, read
every 256 admissions) is the one stop whose position depends on the machine.

## Parallel exploration

<!-- derived-from ../design/native-bfs-parallel.md#why-the-run-is-the-one-thread-run -->
<!-- derived-from ../design/native-bfs-parallel.md#holding-it-correct -->

`Bfs::explore` hands chunks of 128 consecutive unread states (`CHUNK`) to worker threads,
which expand them (`explore/bfs.rs::expand`): compute moves, canonical forms under symmetry, packed
successors and their hashes, a `Probe` per move, and a dense binding number. The caller,
the **reader**, takes the expanded chunks back in hand-out order (`Workers::next`) and does
everything that changes the run: numbering, admission, edges, bindings, violations,
charges, and stops (`Bfs::take`, `Bfs::resolve`).

**N4 (Same run on any thread count).** Let `R_k` be the run of `T` with `k` workers and
`R_0` the run with none (`Threads::Fixed(0)`). If no time budget stops either and each runs
alone in its memory pool, `R_k` and `R_0` have the same states, numbering, parents, edges,
bindings, diagnostics and stop point.

*Proof.* Induction on the moves in reading order `m_1, m_2, …` (by state, then by move
within the state). Let `Σ_j` be the reader's state after `m_j`. Claim: `Σ_j` is the same in
`R_k` and `R_0` for every `j`.

1. *The moves of a state, and their order, are a function of the state.*
   `explore/moves.rs::TransitionSystem::moves_cached_into`, which the BFS calls, and `moves_into`
   both call `reduce/mod.rs::TransitionSystem::moves_of_into`; the first passes its thread's
   step cache, whose contents differ between threads, and a hit is the uncached moves by N1's
   argument (`Twin::StepCache`), on which this step rests. That function goes through
   `each_raw_move`, which iterates the actions in index order and, per action, the bindings
   `each_enabled` yields and the successors `each_successor` yields; without a reduction
   that is all it does. With one, it skips the actions `Reduction::skips` names (a lookup in
   the reduction's `skip` table), rewrites the S part of a T step's successor through
   `Reduction::recanon` and `Reduction::write`, and appends the class moves
   `r.moves[class]`, where the class comes from `Reduction::class_into`. These read the
   state `s`, the system's immutable fields (the `class_of`, `rises`, `reps` and `moves`
   tables) and buffers they clear or overwrite first (`out.reduced`, `scratch`); the
   interior mutability of `reduce/` (the quotient cache of `reduce/cache.rs`, the partition
   dump and the statistics switches) is not on this path, and `Successor::fork`'s thread-local
   buffer (`explore/successor.rs`) and the binder stack of `expr.rs` (`BOUND`) are written before they are read. The one lazily filled field on the path, the system's `plans`
   (`explore/plan.rs::Plans`), is a `OnceLock` of a function of the system's actions and vars, which no run changes. Canonicalization (`Canon`) and packing
   carry no state between calls. A worker and the reader call the same functions,
   so the move list read at `m_j` is the same, and so is each move's `Probe::Loop` or
   `Probe::OrbitSelf` flag, packed successor, hash and binding number. Chunk boundaries
   differ between `R_k` and `R_0` (the reader expands what no worker holds), and nothing
   below depends on them.
2. *The table only grows and never renumbers.* `Bfs` never removes a state; `Seen` inserts
   each state once under the number it was admitted with.
3. *Each resolution returns what `R_0`'s lookup returns.* For a `Probe::Miss` the reader
   looks the successor up itself, in its own table, which by the hypothesis is `R_0`'s at
   `m_j`. For `Probe::SameAs(i)` the successor equals that of an earlier move `i` of the
   same chunk, which was a `Miss` (only misses enter the chunk's dedup map) and which the
   reader resolved at some `m_{j'}`, `j' < j`; the state found or admitted there is in the
   table at `m_j` with that number, so `R_0`'s lookup returns it. A `Probe::Hit(i)` occurs
   only when workers probe the shared table (`Probing::On` or `Forced`), never in a release
   build (`Probing::of_build`); a hit names a row the reader published before the chunk was
   handed out and compares the bytes, so by (2) it is `R_0`'s answer as well. A `Miss`
   under probing is then looked up only among the states admitted after publication
   (`Recent`), or in the whole table when that window no longer holds them all or the reader
   expanded the chunk itself, which is correct exactly when the shared table's lookup has no false
   negatives; that property is the concurrency argument of native-bfs-parallel.md. Kani
   proves it without concurrent writes (N2); with them it is checked only by the twins named
   below and the any-thread test's runs that probe.
4. *Every other update reads only `Σ`.* Binding ids are assigned in first-seen order on the
   reader (`Bindings::id`, `id_numbered`); violations keep the first per name
   (`Bfs::violation`); the stops are evaluated on the reader, at the admission or the edge that causes
   them, and the charge requested is a function of `Σ` (N3).
5. *Work past a stop is discarded.* Chunks expanded after the stop are dropped unread.

Hence `Σ_j` agrees for all `j`, and with it everything the readers below compute. ∎

*Steps that rest on something other than this proof.*

- *The pool.* "Alone" matters: `Charge::cover` succeeds or fails against what the other
  runs of the command hold (`MemoryPool::charge`), and with `RDRA_JOBS` cones run side by
  side. Two mechanisms restore the one-job result, and they use two different tests, here
  called *crowded in the pool* and *met the limit*. In the entity pass,
  `targets.rs::TransitionSystem::run_cones` defines the result as that of the cones run one
  at a time in cone order, each with the room the earlier results leave: a run that was
  crowded in the pool (the `crowded` field of `core-root/memory.rs::Watched`, set when a charge is refused
  although it fits the pool's room alone) or whose peak exceeds that room runs again under
  `pool.with_room(room)`, an explicit room computed from the results before it. A cone whose plan
(`ConePlan`: its system, reduced as the caller asked, its caps and its checks, compared with `==`)
equals an earlier cone's takes that cone's run when that run was complete, taken side by side and
not decided from the symbolic engine's set; the run is a function of the plan, so the cone gets
the run its own would be (twin `Twin::SharedCone`). The safety and property cones' quotients
  are reduced one at a time in target order (`cli/src/verify/jobs.rs`), so what the quotient
  cache holds there is the same on any job count; the entity pass reduces side by side, but
  there a run's result is the one it has alone in its room in cone order, which a cache hit or
  an entry held beside it does not change (`reduce/cache.rs`). native-bfs-parallel.md, "The memory pool",
  argues the same for that rerun. The CLI's safety and property passes
  (`cli/src/verify/bfs.rs::bfs_cones`, the `crowded` flag of `Native` in
  `cli/src/verify/native.rs`) use the other test: `cli/src/verify/bfs.rs::crowded` is
  `met_memory_limit`, true for any `MemoryCapReached` diagnostic, crowded in the pool or
  not. A run that met the limit beside others would stop at another point than it does alone,
  and a safety cone with partner properties would print another state count on another job
  count. So the first run's memory stop marks the cone, and every rerun of both passes goes
  alone under `Caps::alone`, a child
  pool with the room the command's pool has left (`MemoryPool::whole`), which refuses by its
  own room whatever the parent holds. The reruns come after every run of the pass has ended,
  and the results a pass keeps (`BfsCone`, `Plain`, `Native`, `Diag`, the entity pass's
  `Bfs`) hold no charge, the quotient cache being dropped at the end of the entity pass; so
  the room left is the whole room, which a debug build asserts at each rerun. A rerun's stop
  point is then a function of the run alone (N4), the same as at one job, where every run of
  a pass already had the pool to itself; a run that met no limit beside others meets none
  alone, with at least as much room. Evidence:
  `cli/tests/memory_cli.rs::safety_and_property_passes_stop_where_they_stop_one_at_a_time` (main only)
  (1 and 8 jobs at 8 MiB),
  `cli/tests/memory_cli.rs::cones_side_by_side_stop_where_they_stop_one_at_a_time` (main only) and
  `::a_stopped_entity_cone_leaves_its_room_on_any_number_of_threads` (main only).
- *The table under probing* (step 3) holds only on the probe paths, which release builds
  do not take.

*Evidence by twin.*

| Twin | Fast path | Taken in a release build | Twin runs |
|---|---|---|---|
| `Twin::SameAs` | `Probe::SameAs` (chunk dedup) | yes | every `shadow` run |
| `Twin::DenseBinding` | `Bindings::id_numbered` | yes | every `shadow` run |
| `Twin::Seen` | `Seen` lookups | yes | every `shadow` run |
| `Twin::Hit` | `Probe::Hit` | no (`Probing::Off`) | `shadow` runs under `RDRA_ISH_FORCE_PROBES` (one CI run, clinic-ops) |
| `Twin::Recent` | the reader's `Recent` lookup | no | `shadow` runs under `RDRA_ISH_FORCE_PROBES` |
| `Twin::Recycled` | a chunk expanded into the buffers of a chunk already read (`Scratch::spare`) | yes | every `shadow` run, when no probe ran |
| `Twin::SeenGrowth` | the growth of `Seen`'s index, after every insert: the shared table's (`explore/table.rs::Writer`) under probing, the plain one's otherwise | yes | every `shadow` run |

The unit test `explore/tests.rs::a_run_is_the_same_on_any_number_of_threads` (main only) compares 1,
4, 7 and 17 workers with `R_0`, on a complete and a capped run, with probing on at 4
and 17 workers (`probes_at`), not under `shadow`. The loom model, the test-only jitter and a
Miri CI job named in native-bfs-parallel.md, "Holding it correct", do not exist; the table
and arena tests are Miri-aware (`cfg(miri)` in `explore/table.rs`, `explore/arena.rs`) but
no workflow runs Miri.

**N17 (Output independent of `RDRA_JOBS`).** Follows from N4 for each run, from the
in-order collection of `in_parallel` results, for runs that met the memory limit, from
the reruns above, and, for the deadlock check, whose way of reading a graph depends on what
the pool has left beside the other runs, from N14: both ways give the same finding. Evidence:
as N4, and N14's test of a full pool.

## Safety

<!-- derived-from ../design/native-temporal-verification.md#one-graph-three-kinds-of-question -->

**N5 (State rules and `always`).** On a complete `G`, a state rule `R` (D16) is violated
iff some `s ∈ S_G` violates it, and `always(x)` (D19) is violated iff some `s ∈ S_G` and
binding `b` have `trig_b(s) ∧ ¬x_b(s)`. The reported trace is a shortest trace to a
violating state.

*Code.* State rules are evaluated at admission (`Bfs::check_invariants`, before the state
is stored), on the unpacked successor; the first violation per rule name is kept, and its
trace is the parent path (`ComponentRun::trace_of`). A successor reached by a move skips
each rule whose read cells (`explore/admission.rs::RuleReads`: its binders' existence and
every slot of each var its body reads, `pred_reads`, which includes the existence of each
entity a quantifier or a count ranges over) hold the same bits in the successor's packed row
as in its parent's. `always` is evaluated after the run by
`explore/properties.rs::ComponentRun::unsafe_state`: the first state in BFS order where some binding
fails, and its parent path.

*Proof.* Iff: by N1, `S_G = Reach(T)`. Shortest: admission order is BFS order, so the first
violating state admitted has least depth, and its parent path has that length (N1). The
skip changes neither: a rule's truth in a state is a function of the cells it reads (`eval`
reads no other: the Kani harnesses of `cone.rs`, `an_atom_reads_only_its_read_set` and the
two beside it), and a cell's value of its bits (N2), so a successor that agrees with its
parent on the rule's bits agrees with it on the rule (Kani
`a_cell_mask_meets_the_changed_bits_exactly_when_the_cell_changed`, `explore/packing.rs`). The parent was admitted before it; by
induction on admission order, at the parent's admission the rule either held there
(evaluated, or skipped under this same argument) or a violation of its name was already
reported, which stays reported and stops its evaluation on every later state. So each
skipped rule holds on the successor, or would be skipped anyway, and the first violating
state per name is the one a check of every rule finds. A `shadow` build evaluates the
skipped rules too and panics when one is violated (`rule_skip`). For
`always`, `ComponentRun::decide_property` re-evaluates the path's states with
`TransitionSystem::property_failure` and checks, in every build (a `PropertyVerdict::Fault`
otherwise), that the failure is at the last state; that holds because every earlier
state of the path has a smaller `idx` and so breaks no binding. ∎ On a stopped graph a violation found is a path of `G`, hence a trace
of `T`; no violation gives `Undecided`. On the runs N1's closure check reads, the check also
evaluates every stored state on every state rule the run passed, none skipped, and every
recomputed move with `s' != s` on every `after` assertion it passed (`ClosureFault` on a break).

**`after` assertions (D17).** `Bfs::check_after` evaluates each `after(UC)` on every move of
the last step of `UC` read from an expanded state, on the move's concrete successor, before
the successor is resolved. The trace is the parent path to the move's source and the move
itself (`Reach::Step`); the first violating move in reading order has a source of least
depth, so the trace is shortest.

**Stuttering steps of an `after` assertion.** `Bfs::take` skips `check_after` on a move whose
successor equals its source (`Probe::Loop`), so an `after` assertion is never evaluated on a
step with `s' = s`. This is D17's reading, and TLC's: the TLA+ printer emits `[][… => …]_vars`
(`crates/rdra-ish-emit/src/tla/module.rs`), whose subscript exempts stuttering steps. A last
step that only ever stutters makes the assertion vacuous (N18). The model of
`tests/vacuous.rs::an_assert_after_a_step_that_only_stutters_holds_vacuously` shows it:
`Touch` sets `Order.status := open` on a row created `open`, and
`after(Touch).assert(Order.flag == true)` with `flag` false and never written. Every `Touch`
step is a self-loop, so the assertion holds and the vacuity check reports
`Vacuous_AfterAssert_Touch_0`; with `Touch` setting `closed` the assertion is violated. The
test asserts the vacuity at one and two instances and the violation at one.

### Step forms and order forms

<!-- derived-from ../design/native-temporal-verification.md#one-graph-three-kinds-of-question -->

**N6 (`stable`, `unchanged`).** On a complete `G` the property is violated iff some edge
`(s, s')` with `s ≠ s'` and some binding `b` have `step_breaks(p, b, s, s')`
(`lasso.rs::TransitionSystem::step_breaks`, the condition of D19). The reported trace is a
shortest trace ending with a breaking step.

*Proof.* Iff: by N1 every step from a reachable state is an edge; steps with `s' = s` break
neither form by D19, and the code skips them (`breaking_step` requires `e.from != e.to`).
Shortest: `breaking_step` takes the first breaking edge in edge order; edges are stored in
the order of their sources' `idx`, so its source has least depth among the sources of
breaking edges, and the trace (parent path plus the edge) has depth + 1 steps. ∎

**On the engine's set.** The symbolic engine (N21) reads N5's `always`, N6 and N7 off
`R = Reach(C)` (`symbolic/property.rs::breaks`). For N6 it asks whether a state of `R` with
`trig_b` and `x` is in the pre-image of the states of `R` with `pres_b` and `¬x`
(`unchanged` once per value of the column, with `x` "the column holds it"). *Lean.*
`proofs/lean/RdraIsh/SetClosure.lean`, `LTS.stable_iff`: the property holds iff none is. The
pre-image keeps the steps with `s' = s`, which go from no state of `x` to one of `¬x`. For N7
it grows the states with `trig_b ∧ q_b` backward inside those without `trig_b ∧ p_b`;
`LTS.precedes_iff`: the property fails iff an initial state is in that closure.

**N7 (`precedes(p, q)`).** On a complete `G` the property is violated iff for some binding
`b` there is a path of `G` from an initial state, through states where `trig_b ∧ p_b` is
false, to a state where `trig_b ∧ q_b` holds (and, being on the path, `trig_b ∧ p_b` is
false there too).

*Proof.* This restates D19 on `G` by N1. `ComponentRun::unlatched_state` runs a
multi-source BFS per binding from the initial states where `trig ∧ p` fails, through such
states, and stops at the first state where `trig ∧ q` holds; the shortest path over all
bindings is reported (the first binding on a tie). A BFS on the subgraph finds a shortest
path in it, and a violation trace must lie in it, so the trace is shortest. ∎ The
check in `decide_property` holds because a binding that failed earlier on the
chosen path would have a shorter path of its own.

## Recoverability

<!-- derived-from ../formal-verification.md#recoverability-on-a-cone -->

**N8 (`can_reach(g)`).** On a complete `G`, `can_reach(g)` (D22) fails for binding `b` iff
some `s ∈ S_G` with `trig_b(s)` is not in `Can_b`, the least set containing the states
where `pres_b ∧ g_b` holds and closed under predecessors that satisfy `pres_b`.

*Proof.* `Can_b` is the least fixpoint of `X = (pres ∧ g) ∪ (pres ∩ pre(X))`, the CTL
`E[pres U (pres ∧ g)]`, and on `G = Reach(T)` with every step an edge (N1) it is exactly the
set of D22. `reach.rs::TransitionSystem::reach_failure` marks the goal states and closes
backwards through `Adjacency::mark_backward` with `within = pres`; self-loops are dropped
from the adjacency, which does not change reachability. The first trigger state not marked,
in BFS order over all bindings, ends the reported trace, which is therefore shortest. ∎

A stopped graph must not be read: an unexpanded state has no out-edges and would look
stuck. The guard is the match arm `Target::Reach(i) if !cones[at].run.complete` in
`targets.rs::TransitionSystem::answer_targets`, which records the property as
undecided; `reach_failure` and `TransitionSystem::verdict` also `assert!` completeness in
every build.

**On the engine's set.** The symbolic engine (N21) reads the same set off `R = Reach(C)`
(`symbolic/reach.rs::unreached`): with `A = {s ∈ R. pres_b(s)}`, `symbolic/deadlock.rs::into`
joins to `{s ∈ A. g_b(s)}` the states of `A` that step into it, until none joins. *Lean.*
`proofs/lean/RdraIsh/SetClosure.lean`: the loop ends at the states of `A` with a path inside `A`
into the goal, in whatever order the relations join (`grow_iff`), and `can_reach(g)` holds iff
every reachable triggered state is among them (`LTS.canReach_iff`). Not derived: that
`Ops::pre` returns the pre-image, which the comparison with `reach_failure` in row N8 tests.

The tests, the naive oracle of `tests/oracle.rs` and what they leave open
(among it, that the reported state is the first in BFS order rests on the proof above) are
in [row N8](./claims.md#c-the-native-verifier).

## Deadlocks

<!-- derived-from ../state-derivation.md#deadlocks -->

**N14 (Deadlock).** The finding is the one [semantics.md, D25](./semantics.md#d25)
defines. On a complete entity-cone graph, an open value `v` of a lifecycle column `c` of `E`
(not `@end`, and with some `transitions` arm from `v` to another value: `findings.rs::exits`
and `has_way_on`, which `findings.rs::deadlocks` filters on; a value whose only way out is a
delete is an end state and never reported) is reported stuck iff some `s ∈ S_G` and slot `k`
have `E[k]` present, `c[k] = v`, and no path from `s` through states where `E[k]` is present
reaches an edge that changes `c[k]` or makes `E[k]` non-present. The state reported is the
least such `s` in BFS order (over all slots).

*Proof.* Fix a column and a slot `k`. Call a state *held* when `E[k]` is present in it, and
let `L` be the least set of held states that contains every held state with an edge to a
state that is not held or has another value of `c[k]`, and every held state with an edge
into `L`. `L` is `E[present U leave]` per slot, as in N8: a held state is in `L` iff a path
through held states reaches a leaving edge. A state not in `L` has no such path, which is the
definition. `findings.rs::TransitionSystem::deadlocks` computes `L` in one of two ways, and
reports for each open value the minimum over `(idx, k)` of the held states at that value
outside `L` (`findings.rs::TransitionSystem::first_stuck`).

- *By predecessor lists* (`findings.rs::leave_cells`). It marks the sources of leaving
  edges and closes backwards through held predecessors (`Adjacency::mark_backward` on
  `explore/graph.rs::Graph::backward`, which drops self-loops; a self-loop adds no state to
  `L`). The marks are `L`: every state marked has a path of held states to a leaving edge,
  and the closure ends only when no held predecessor of a marked state is unmarked.
- *By sweeps* (`findings.rs::leave_sweeping`). It reads the run's own edge list and no
  predecessors: each sweep goes over the states from the last to the first and marks a held
  state with an edge that leaves or enters a marked state, and the sweeps repeat until one
  marks none. Every mark is justified by the rule that defines `L`, so the marks stay inside
  `L`; when a sweep marks none, the marked set is closed under that rule, so it contains `L`.
  A sweep that marks none exists because each other sweep marks at least one of finitely many
  states.

Which way runs depends on the run's memory pool, and the finding does not, since both give
`L`. The lists and the columns read beside them (`findings.rs::TransitionSystem::backward_bytes`:
`Graph::backward_bytes`, which on a run of at most `u32::MAX` moves is four bytes per move and
twelve per state, and three bytes per state for each pair of a column and a slot) are asked of
the pool the run is charged to (`Graph::hold`, [N3](#memory-accounting-and-the-stop-rule)).
When the pool has that much left, or the run is under no pool, the lists are built and the
pairs run side by side; when it has less, the sweeps run, one pair at a time, and hold
nothing against the pool. So whatever cones beside it hold, a cone's deadlocks are those of
its graph alone (N17). The states a stuck instance stays in, over which the finding says what
blocks each exit, are those a path from the reported state reaches, read off the run's edge
list in breadth-first order with each state's successors ascending (`Graph::reach_from`), so
no successor lists are built. ∎

On a stopped graph every candidate value is `Progress::NotDecided`. Both ways read the
column's and the slot's cells of every state, which `States::column` reads into a byte per
state, through `Packing::cell`, and the trace unpacks whole states (`States::at`, `Packing::unpack`), so they rest on
N2's preconditions. A `shadow` build holds `first_stuck`, on either way, to
`findings/reference.rs`, which reads every cell from the packed rows per edge (`can_leave`)
and per state (`Twin::FirstStuck`); it runs the sweeps beside the lists on every check of a run's own moves that
builds the lists and compares the two (`Twin::LeaveSweeping`); and it holds `reach_from` to
`Adjacency::forward_from` on the successor lists (counted with `Twin::BackwardAdjacency`).
`tests/deadlock.rs::a_full_pool_reads_the_same_deadlocks_without_the_predecessors` fills
a run's pool and compares the findings with those of a run under no pool, on five models, one
of which needs a second sweep.
The evidence is in [row N14](./claims.md#c-the-native-verifier). The naive oracle there picks
the open values with the checker's own filter (`exits`, `has_way_on`), so a fault in which
values count as open passes it.

## Vacuity

**N18 (Vacuity).** `targets.rs::TransitionSystem::vacuity` reports a state rule or `after`
assertion as vacuous only on a complete run of its cone, only when the run reports no
violation of it, and only when no stored state meets one of its premises
(`unmet_of_rule`, `unmet_of_assert`). It is a warning and changes no verdict (D18).

*Proof sketch.* On a
complete plain run "no stored state" is "no reachable state" by N1 and N2, so only under
N2's preconditions, which the build enforces: a store that merged two states would print a
false vacuity warning for the premise only the merged-away state met. On a reduced run or a
run up to symmetry the stored states are representatives; that a premise met by some
member of a class is met by its representative is theme (a). The `after` premise is read
from the step's ends (`ComponentRun::step_ends`): on a run that keeps its edges, from the edge
list, where an edge moves when its ends differ or it is an orbit self-edge
(`explore/graph.rs::ComponentRun::step_ends_with`); on a run that keeps none (one under
`Caps::stop_when_all_violated`), from what `Bfs::push` recorded on every move
(`explore/edges.rs::StepEnds::read`).
`Ends::moved` records whether a move of the step changes the state (an orbit self-edge does),
and only such moves count, so the premise agrees with the check, which is never evaluated on a
self-loop (`Probe::Loop`). A step that only stutters is its own vacuity reason
(`UnmetPremise::OnlyStutters`). ∎ The step not derived here is the one to representatives on a
reduced or symmetric run, which is theme (a).

Properties have a check of the same kind, `targets.rs::TransitionSystem::property_vacuity`,
on a complete run of the property's cone: it warns when no stored state, under some binding
of the binders to present rows, meets the `.along` link together with the form's own
condition (the trigger of a `leads_to`, what a `stable` keeps, the `.when` of an
`unchanged`, the second condition of a `precedes`, the one that must be preceded). For `always`, `eventually`
and `leads_to` under `verify` it is read off the run that decides the property; for `stable`,
`unchanged` and `precedes`, and under `check` and `states`, off a run of the cone made for it
(`targets.rs::TransitionSystem::vacuous_property`); `verify` makes that run for every `stable`,
`unchanged` and `precedes` and prints its warning only when the property holds
(`cli/src/verify/bfs.rs::explored_properties`). It changes no verdict.

## Cones decided from a symbolic set

<!-- derived-from ../design/symbolic-engine.md#soundness -->
<!-- constrained-by #explicit-state-exploration -->

`verify` hands each plain or reduced entity cone, each safety cone the safety pass runs alone
and the value-classes retry (A31) to the symbolic engine first (`symbolic/`, the
[design](../design/symbolic-engine.md)), and so does every other cone run through
`targets.rs::ConePlan::run`: the cones of state rules and `after` assertions alone that
`check` and `states` run, those of `check`'s guard mutants (`guards.rs::guard_dependencies`)
and of the bound escalation of `verify --prove`. `RDRA_ISH_SYMBOLIC=0` stops the engine
deciding anything; the count that gates the value-classes retry is still the engine's (A31). The engine
holds the cone's reachable set `R` as a multi-valued decision diagram over the cone's cells, in
a variable order computed per system from the read and write sets of its actions or of their
bindings, or of its actions' ways, or row by row, or searched for on a small part of the system (`symbolic/learn/search.rs`), whichever closes the set first within a share of the work (`symbolic/order.rs`, `symbolic/learn.rs::Order`, `::reach_within`), and computes it by saturation, in rounds
(`symbolic/saturate.rs`) while its cost guard applies and past it in one pass that learns as it
saturates (`symbolic/learn/live.rs`). That pass may ask a group projections `R` turns out not to
hold; their moves are dropped once `R` is closed (`Live::drop_unreached`, held to a projection of
`R` per group by the `symbolic_unreached` twin), so the readers read moves `R` has. It learns each
action's relation from the move generator, which is its only semantics: for each distinct
projection of the set onto the cells a group reads (`Plan::reads`; a large action is learned
one binding at a time on `TransitionSystem::step_cells`, and a binding one way its guard
holds at a time, `symbolic/lift.rs`; a reduced cone through the reduced move function, its
class moves on the class key, and a T action that can move the class on its own reads, with
its class part read off the rise table and joined to its raw relation,
`symbolic/learn/split.rs`, or under `RDRA_ISH_SYMBOLIC_SPLIT=0` on its reads plus the class
key), it asks for the moves twice, with the other cells filled in two ways, and
keeps them only when the two calls agree (the two-fill check, `symbolic/learn.rs`). When the
engine finishes `R` within its work budget, its cost guard and the memory pool, `R` passes its
certificate, and the readers decide every check of the cone with no finding, the cone runs no
BFS (`symbolic/decide.rs::decide`). Every other cone runs explicit BFS, and the sections above
apply to it.

**N21 (the set).** If the engine decides a cone `C`, then `Reach(C) ⊆ R`, and `R = Reach(C)`.

*Proof sketch.* Before it decides, every build checks the certificate
(`symbolic/certify.rs::certify`): (1) every initial state of `C` is in `R`; (2) the image of
`R` under every learned move lies in `R`, through relations built again from the moves the
learner recorded; (3) every projection of `R` onto a group's read cells was asked of the move
generator and passed the two-fill check, or fails a condition the group's step needs
(`symbolic/learn/blocked.rs`), so that no step fires from it; on a set learned split, (4) each split event's
relation is built again as the join of its raw moves and its class part, and no state of `R`
takes a raw move into a pair of key and written values the rise table does not hold, so the
learned relation of a split action is the reduced move function's on `R`. Let `L` be the learned relation, and assume `Local`:
an action's moves from a state depend only on the state's values on its group's read cells.
The Lean theorems also assume that on a cell where the two fills agree every state of `R`
holds that value (`hfill`); the certificate does not check it, and it is read from the code:
the second fill is the first plus one modulo the cell's domain (`symbolic/learn.rs`; with no
initial state both are zero and `R` is empty), so the two agree only on a cell of one value, and the learner admits no value outside a cell's
domain (`GaveUp::OutOfDomain`).
By (3), the steps of `C` from a state of `R` are exactly its `L` steps
(`proofs/lean/RdraIsh/SymbolicCert.lean`, `SymCert.step_iff_learned`, with the move read off
the two calls the generator's by `SymCert.decode_upd`). By (1), (2) and induction on the length
of a path, every reachable state of `C` is in `R` (`SymCert.covers`,
`SymCert.certificate_covers`). A group per binding meets `Local` on `step_cells`
(`SymRefine.lean`, `SymAct.Sys.Bound.local`), and the groups per binding together have the
cone's relation (`SymAct.Refine.next_eq`); a group per way a guard holds is covered by
`SymLift.lean`. For equality, saturation builds `R` from the initial states by adding images
under `L` only, so `R` is the least set that holds them and is closed under `L`; its states
are `L`-reachable, and the `L` steps from `R` are steps of `C`, so `R = Reach(C)`
(`SymCert.eq_reach_of_least`). ∎ Four steps are not derived. First, `Local` of the code's
groups: the certificate does not check it, and the two-fill check catches a step that reads a
cell outside its group only where the two fills tell that cell's values apart. Second,
`hfill`: the certificate does not check it either, and it is read from the code as said above
(the two fills of `symbolic/learn.rs`, and `GaveUp::OutOfDomain`). Third, that a projection
the guards rule out has no move: each condition read there is one `each_bound_move` or
`each_lifted_move` requires, evaluated by the same `eval` on the cells `pred_cells_bound`
names; `symbolic/learn/live/tests.rs::the_guards_rule_out_only_rows_with_no_move` asks the
move generator every such row of some samples, and the `symbolic_blocked` twin those of the
sets a `shadow` build closes. Fourth, that
saturation computes the least set: `symbolic/tests.rs::saturation_reaches_the_explicit_closure`
holds it to an explicit closure on random relations,
`symbolic/learn/live/tests.rs::the_pass_reaches_what_explicit_bfs_reaches` holds the one pass to
explicit BFS, the `symbolic_live` twin holds its set to the rounds', and the `symbolic_set` twin holds `R` and
its count to explicit BFS's, in a `shadow` build, on every cone the engine decides within
`MOST_STATES` states, on a cone a reader's finding or width sends to a complete explicit run, and on the cones whose explicit run it runs beside (`symbolic/mod.rs::beside`); a set past `--max-states`
(`Fallback::StateCap`), one a later pass reads past `MOST_STATES` states, one decided after its explicit run stopped at the memory limit (`symbolic/decide.rs::decide_at_memory_limit`), or one only counted (A31) is not compared. The count printed is `R`'s, so the count is `|Reach(C)|` by equality. A cone whose
count passes `MOST_STATES` (4,294,967,295, the most states one explicit run numbers), within
`--max-states`, is decided from the set and prints its count in full; it has no twin.

**N22 (the readers).** The engine decides `verify`'s entity cones, and the cones of rules and
assertions alone of `check`, `states`, the guard mutants and the escalation, at any count, and the cones
named below only past `MOST_STATES` states or as said there. A cone it decides prints what a complete explicit
run of it would print: `ok` on each invariant and `after` assertion, no deadlock (N14), none of the
findings of the readers (the error `NoWitness` and the warnings `NeverRuns`, `ArmNeverTaken`,
`ValueNeverChosen`, `VacuousRule`), and its count. The engine prints no counterexample and no
finding.

*Proof sketch.* Each reader runs its own code on the distinct projections of `R` onto the
cells it reads (`symbolic/read.rs`); the invariant reader reads each binding of a rule's
binders on its own projection, onto the binders' existence at their slots and the cells the
body reads with the binders fixed there (`pred_cells_bound`), and a state breaks a rule
exactly when its body fails at some binding of present slots; the vacuity reader reads each
premise of a rule the same way, as `TransitionSystem::meets` asks for some binding of the rows
it reads. A reader of steps (the `after` assertions and the arms) reads an
action's moves group by group and, within a group, per set of cells the moves write
(`symbolic/read.rs::View::each_move`): on the projection of `R` onto the cells the group reads,
the cells those moves write and the reader's own, each row stepped by the moves learned for its projection
onto the group's reads. Whether an action runs is whether some move of it was learned
(`View::runs`), on the projections of `R` that the certificate's clause (3) shows were all asked. A successor differs from its source only on the cells its move
writes, so the cells outside that projection change nothing the reader reads. The deadlock reader is a
backward closure on the learned relations, constrained to `R` (`symbolic/deadlock.rs`), computed
by saturation and held to the plain iteration by the `symbolic_stuck` twin. A
finding no trace shows sends the cone to explicit BFS (`symbolic/decide.rs::Fallback`). A
violated rule or assert and a deadlock the engine prints with a trace it found on `R`
(`symbolic/witness.rs`): a path from an initial state built of moves of the move generator,
which replays through the step relation and lifts before it prints, as an explicit run's does
(N16), so the finding's state, or step, is reachable in `C`. A rule's or an assert's
violation is then read on that state or step by explicit BFS's own code. A deadlock's stuck
state `t` is reachable, and no path in `R` moves its slot; every path of `C` from `t` stays in
`Reach(C) ⊆ R`, so none moves it in `C` either, and the exits are read over the closure of
`t` in `R`, which is the closure of `t` in `C`. A verdict with no finding needs only
`Reach(C) ⊆ R`: a state rule that
holds on `R` holds on `Reach(C)`; an `after` assertion that holds on every `L` step from `R`
holds on every step of `C` from a reachable state, which is such a step (N21); and a reachable
state the deadlock reader finds can leave its value can, since its `L` steps are its steps in
`C`. A warning is reported when no state of `R`, or no `L` step from it, meets a condition, so
on a set larger than `Reach(C)` a reader could miss one; the absence of a warning needs
`R = Reach(C)`. ∎ Not derived: that each reader's code computes its condition on `R`. The
`shadow` twins `symbolic_readers` and `symbolic_reduced_readers` hold each reader's verdict to
the explicit run's, both ways, `symbolic_invariants` and `symbolic_vacuity` hold the invariant and vacuity readers' verdicts
to one projection onto every slot of the rule's cells, and
`cli/tests/verify_cli.rs::the_symbolic_engine_changes_nothing_verify_prints` holds the output
with the engine on to the output with it off, byte for byte; `symbolic_traces` holds each
traced finding to explicit BFS's (the same check, the same deadlock's exits at the trace's last
state, and a trace no shorter than explicit BFS's).

The cones the engine leaves to explicit BFS: a run that gathers entity views (the entity cones of `check` and
`states`) or has a deadline, a count past `--max-states` (so N15 holds as for BFS), a reader's
projection past the memory pool (or past 2^20 rows, `ROW_CAP`, in a run with no pool) or diagram past the most nodes its
numbers name, a reduced cone whose
reader would read an `S` action, or an `S` cell beside the moves of a T action learned split
(the moves read there are the raw ones, whose `S` cells are the source's), a give-up (`symbolic/learn.rs::GaveUp`: the work budget
(`symbolic/mod.rs::work_of`: `--work`, by default 5 × 10^8 units, and on an S 10^8 (`s_work_of`), of 2 × projections + relation cells / 40 + 2 × nodes made and the steps of the one pass, over every order tried, `symbolic/learn.rs::work`; the refinement of an S spends what the engine left of it), the
cost guard, the memory pool, a diagram past the most nodes its `u32` numbers name (`symbolic/mdd.rs::id_room`), a count past
`u128::MAX`, moves the two-fill check rejects, a value outside its cell's domain, a class the
reduction's tables do not hold), and a failed certificate, which a `shadow` build turns into a
panic. A set whose certificate or a reader's diagram passes its pool or the most nodes its numbers
name is decided once more on the set closed in another order before the cone is left to explicit BFS
(`symbolic/decide.rs::decide`). Explicit BFS gets a cone only where it can finish it
(`symbolic/fit.rs`): at most `symbolic::bfs_states()` states, and a store, as
`explore::store_bytes` models it, within half the room of the command's pool. Both
are counts, so the route is the same on every machine at the same `--memory`. A cone the cost
guard stops runs explicitly under the caps that rule sets and the cost cap
(`symbolic/fit.rs::cost_cap()`, 8,000,000 states), the time term of a run whose count is
not known (`targets.rs::guard_capped`), and to 10,000 states only where the engine first counts more states than those caps let a run hold (`targets.rs::TransitionSystem::run_capped`), as does one the engine left at its work budget having
counted more states than explicit BFS can finish, or after such a run had stopped
(`targets.rs::TransitionSystem::run_after_engine`, in `verify` alone), which is `not decided` when those caps stop it, and one the engine left at the memory pool
runs to at most `symbolic::bfs_states()` states, where it stops as at the memory limit
(`explore/mod.rs::Caps::states_past_memory`, in `verify` alone); and, for the guard,
when they stop it (`ComponentRun::past_room`) the engine decides it again without the guard
(`targets.rs::ConePlan::run`, and for the safety pass and the value-classes retry
`TransitionSystem::decide_past_room` and `classes.rs::TransitionSystem::from_set_past_room`);
a run that ends, or stops once every check fails, is the cone's run, as it is with the engine
off; so a cone the guard stops prints what explicit BFS prints, unless its run passes those
caps or stops at the memory limit, where the engine decides it without the guard
(`symbolic/decide.rs::decide_at_memory_limit`). A cone whose graph a later pass reads
(`every_check`) runs explicitly where explicit BFS can finish it, its moves read off the set
(`fit::moves`); where it cannot, the engine decides it, and `Shared::decide_on` decides the
safety cone on that system from the set, with every check holding and none vacuous and the
set's certificate in place of the closure check (`ClosureSkip::Set`). A safety cone that no
entity cone shares is decided the same way where explicit BFS cannot finish it
(`TransitionSystem::decide_past_bfs`), and, when the engine's cost guard stopped it, once its
explicit run passes those caps or, run alone, stops at the memory limit, as its own run, which
reads the vacuity of its checks and of the cones it covers; within `MOST_STATES` and past
1,048,576 states its line prints the closure note an explicit run's line prints. A safety cone that may run up to symmetry
or has a havoc split runs as without the engine. The engine also decides the rewritten cone of
the value-classes retry ([cones.md](./cones.md#value-classes-of-an-undecided-safety-cone)).

*The memory limit.* A cone decided from the set holds no store, and the engine keeps every
decision it certifies, at any memory limit: the cone prints what a complete explicit run of it
would print, by N21 and N22, whether or not explicit BFS would have finished within the limit.
A cone explicit BFS stops on at the limit prints `not decided` with the engine off
(`RDRA_ISH_SYMBOLIC=0`) and may print its verdict with it on. That includes a cone the
engine first leaves to explicit BFS, one a later pass reads or with a finding no trace shows:
when its explicit run stops at the limit (alone, in the safety pass), the run is dropped and
the engine decides the cone as one explicit BFS cannot finish
(`symbolic/decide.rs::decide_at_memory_limit`, `targets.rs::ConePlan::run`,
`TransitionSystem::decide_at_memory_limit`), so it prints what it prints there. The cones after a decided cone
have more room than with the engine off, by the store it would have held, so a later cone that
stops at the limit with the engine off may finish with it on. A cone past `MOST_STATES` states
that the engine decides from its set is `not decided` with the engine off at any limit. A
set-decided cone of at most 2^20 states prints no `closure not checked` note, where its
explicit run would past 2^24 moves: the set does not count moves
(`cli/src/verify/bfs.rs::closure_note`). These are the only outputs of a cone the engine decides that differ from the engine-off run.
The partition of a sub-lifecycle (A30, [cones.md](./cones.md#the-partition-read-off-the-symbolic-set))
also takes another route with the engine off, so a cone it reduces can print another count:
an identity partition past the cell budget ends the attempt on the explicit route but stops as
`TooLarge` on the symbolic one, after which the split without inputs is tried when the split
had inputs or folds
(`reduce/mod.rs::TransitionSystem::reduced_with`), and an `S` whose explicit run stops at the memory limit reduces nothing with the engine off
(unless `--symmetry always` runs it again up to `H`), where the engine may partition it. `RDRA_ISH_SYMBOLIC=0` leaves every decision to explicit BFS; the value-classes
retry (A31) still counts with the engine its rewritten cone (`classes.rs::TransitionSystem::from_set`), which decides whether the retry runs, and the cone before the rewrite, whose count its line prints (`N before value classes`).

**N23 (the engine's memory).** The engine's structures are charged to the cone's memory pool,
the pool a BFS store charges (`symbolic/meter.rs`): the diagram, the memos and the scratch tables set their share from their lengths and
capacities before they grow; the projections asked and the moves learned are checked every
1,024 projections, and the relations after each is built. When the pool refuses, the engine gives up and drops its
structures, and the cone runs explicitly with the whole room. A refusal within the pool's room
means cones beside it held the rest; the cone then runs again alone, in cone order, so where
the engine gives up depends on the cone and the room, as where explicit BFS stops does (N17).

What is charged (`symbolic/meter.rs::Part`): the set's diagram with its unique table and the
memo of `union`; saturation's memos; the projection being asked and its rows; a reader's
projection, its diagram and its rows; the projections
asked and the moves learned; a round's relations, and the certificate's; the tables of a
count, a projection and a collection; the deadlock reader's sets, which it makes in the set's
diagram, and its memos, charged as saturation's are (`symbolic/deadlock.rs::Ops`); and, for
the partition of a sub-lifecycle read off the set
([cones.md](./cones.md#the-partition-read-off-the-symbolic-set)), its map, set and tuple
stores, its first labels, the memos of its loop marks (`Part::Marks`,
`symbolic/partition/ops.rs::Charged`), its tries and the memos of its operations on maps
(`Part::Refinement`), and its class moves: the walks that read them
(`symbolic/partition/mod.rs::PairWalk`) and the tables `of_symbolic` reads the classes into
(`Part::Classes`, `symbolic/partition/mod.rs::SymPartition::hold`). The pool alone bounds the deadlock reader's diagram
(`symbolic/deadlock.rs`), as it bounds the refinement's map stores: no node cap applies but the most nodes their numbers name
(`symbolic/partition/store.rs::id_room`). In a run with no pool a diagram holds at most `symbolic/mdd.rs::NO_POOL_NODES` nodes
and a map store `symbolic/partition/store.rs::NO_POOL_NODES`. A refusal while the certificate or
a reader runs voids the decision as a give-up for memory does (`symbolic/decide.rs::decide_in`, which
reads the meter after each), and a refusal while the loop marks are read stops the partition's
route as a refusal during the refinement does (`symbolic/partition/mod.rs::SymPartition::stopped`, read by
`reduce/partition/symbolic.rs::of_symbolic`), and so does a refusal of a walk or of
`of_symbolic`'s tables, so no result made after a refusal is used. The most the structures
held (`Meter::most`) takes only what the pool covered, so it never passes the pool; what
the pool refused is told apart (`refused_mib`).
Evidence: `symbolic/tests.rs::the_engine_gives_up_when_its_pool_refuses_what_it_holds`,
`::the_pool_stops_the_deadlock_reader`, `::the_partition_stops_when_its_pool_refuses_what_it_holds`,
`::the_loop_marks_stop_when_the_pool_refuses_their_maps`,
`::the_loop_marks_stop_when_the_pool_refuses_their_memos`,
`::the_refinement_and_its_walks_stop_when_the_pool_refuses_them` (whose walks charge from
helper threads, whose refusals the cone's run reads through `memory::note`) and
`core/symbolic/tests.rs::the_meter_counts_a_refused_growth_apart`.

Not charged: the memo of a projection (`symbolic/mdd.rs::Mdd::project`), the certificate's
memos, the numbering of a refinement round's new blocks, the rise moves' index, the walk of
`SymPartition::blocks_where`, and a table's old buckets while it doubles. A `shadow`
build's references of the partition's class moves and loop marks run on copies of the store
that no meter counts (`symbolic/partition/reference.rs::store_copy`), so a twin neither takes
room from the run's pool nor is refused by it.

**N24 (liveness on the set).** The engine decides the cone of an `eventually` or a `leads_to`
on `R` (`symbolic/liveness.rs`), and gives the verdict the criterion of N9 gives on the complete
graph. A violation where explicit BFS can finish the cone is not printed from `R`: the explicit
run decides the property again (`live.rs::LiveRun::decide_liveness`).

*Proof sketch.* `R = Reach(C)` by N21, and the learned relations are the moves of `C` from it,
less those that change nothing, which N9 leaves out too. Fix a binding. Let `N` be the states of
`R` where the goal fails, and `F` the closure of the triggered states of `N` under the moves
inside `N`. N9's criterion asks for a stop or a fair component that a triggered state reaches
inside `N`, and every state so reached is in `F`. The stops are the states of `F` where no fair
instance has a move, read against all of `R`, since a step that leaves `N` still enables its
instance.

A move on a cycle changes each cell from one value to another that the cycle leads back from,
so it lies inside a strongly connected part of that cell's values. Dropping the other moves
(`cyclic`) keeps every cycle, and the kept moves are moves of `C`, so it adds none.

*Layers.* `Z_0 = F`. `Z_{k+1}` keeps, per fair instance in turn, the states a path inside the set
reaches from a state where the instance is disabled or that its step inside the set enters, and
then those a path reaches after one move. A fair cycle inside `Z_k` stays: each of its states
is reached along the cycle from where it meets the instance. So an empty layer shows there is no
fair cycle. When `Z_{k+1} = Z_k` is not empty, take a component of it that no other component of
it leads to. Each of its states is reached from a state that meets the instance, and that state,
and the source of the step that entered it, lie in the component, as nothing outside leads in.
So the component meets every fair instance and has a move: it is a fair component.

*Fixpoint.* `fair_paths` is the same argument backward, on a component that leads to no other. ∎

The sets are finite and only shrink, so both searches end. They must agree, and one step of
each move from `F` must stay in `F` or leave `N`; otherwise the engine gives no verdict. A lasso
passes N11's checks before it prints, so a wrong search cannot invent one. On a reduced cone a class that loops inside itself is a stop under `WF_vars(Next)` that
the moves do not show, so there the engine decides `Plain`, and `WF_vars(Next)` with the marks of
`Reduction::can_loop` as stops ([A15](./cones.md#wf_varsnext-on-a-reduced-cone)). Lean proves that each
search ends at a set that is empty exactly when `F` holds no fair component
(`SetSearch.lean::LTS.forward_iff`, `::LTS.backward_iff`), that `cyclic` drops no move on a cycle
(`::Pruned.keeps_cycle`), and the verdict (`::LTS.liveHolds_iff_loop`). Not derived: that the
code of the set operations computes them. The `shadow` twin `symbolic_liveness` holds the verdict
to every complete explicit run's.

## Liveness

<!-- derived-from ../design/native-temporal-verification.md#liveness-by-fair-components -->

### The fairness model

The fairness conditions are those of D20: `Fair_P`, weak fairness per fair instance
`(a, κ)`, where `κ` is the slots of `a`'s non-`New` parameters
(`types.rs::Property::fair_instance`), and `WF_vars(Next)`. A run decides a liveness form
under `Plain` (`Fair_P` alone) or `WfNext` (`Fair_P ∧ WF_vars(Next)`)
(`lasso.rs::Fairness`). There is no strong fairness anywhere in the language, the
printer, or the checker. On `G` define, for a state `s`:

- `En(s)`: the fair instances that label an edge from `s` to a state `≠ s`
  (`explore/liveness.rs::FairSteps::enabled`); `Moves(s)`: some edge leaves `s` to a state `≠ s`
  (`FairSteps::moves_on`).
- For a set `C` of states, `Tk(C)`: the fair instances that label an edge `(u, v)` with
  `u ≠ v` and `u, v ∈ C`.

By N1 and the definition of enabledness in D20 (some binding extending `κ` has a successor
`≠ s`), `En(s)` on a complete `G` is the set of fair instances enabled at `s` in `T`, and a
step `s → s'` with `s ≠ s'` takes every fair instance that labels an edge from `s` to `s'`.

**Assumption τ (a step that changes nothing takes nothing).** This document names τ the clause
of [D20](./semantics.md#d20) by which a fair instance `(a, κ)` is taken only by a step
`s → s'` with `s' ≠ s` (some binding of `a` extending `κ` moves `s` to `s'`), although D13
allows a step with `s' = s`. N9's (⇒) direction uses it twice; the counterexamples of (⇐), and
with them N10 and N11, do not depend on it. The code and the TLA+ output read D20 the same way:
`fair_steps` keeps only edges with `from ≠ to`, and the printer's `WF_vars` takes `⟨A⟩_vars`
steps only. D14's behaviors are sequences of states without action labels, so a step `s → s'`
takes every fair instance that labels some edge from `s` to `s'` (`En`, `Tk` above;
`lasso.rs::unfair_loop` likewise), as `⟨A⟩_vars`, a predicate on the pair of states, reads it.
Without τ, a behavior that stutters forever at a state where an instance `(a, κ)` has both a
self-loop and a move to another state would take `(a, κ)` infinitely often on the self-loop
and satisfy `Fair_P`, while the code does not count that state as a stop; an `ok` would then
not be licensed by D20 and D21.

### The check

Fix an `eventually(x)` or `leads_to(x, y)` with `cause`, `goal` as in D21, a binding `b`,
and a fairness `F`. Let `N_b = {s ∈ S_G : ¬goal_b(s)}` and `E_N` the edges of `G` with both
ends in `N_b` and different ends. A **stop** is `s ∈ N_b` with `En(s) = ∅` (`Plain`) or
`¬Moves(s)` (`WfNext`). A strongly connected component `C` of `(N_b, E_N)` is **fair** when
`|C| ≥ 2` and every fair instance enabled at every state of `C` is in `Tk(C)`. The **ends**
are the stops and the states of fair components. On the reduced graph with looping classes
(`decide_liveness_reduced`, under `StopRule::Looping`), a state of `N_b` with no fair instance
enabled is also a stop when its class can loop (`Reduction::can_loop`), not only when it has no
move; that this is sound is theme (a).

**N9 (Liveness by fair components).** On a complete `G`, if some `s ∈ S_G` with
`trig_b(s) ∧ cause_b(s) ∧ ¬goal_b(s)` reaches an end by a path of `E_N` (of length zero
included), the property fails for `b` under `F` (⇐). Under assumption τ the converse holds
too (⇒), so the property fails iff such an `s` exists.

The hypotheses are N1 (the graph is `T`'s reachable states and all their edges, finitely many)
and D20's reading of a taken instance, τ included. `proofs/lean/RdraIsh/Search.lean` states the
check over them: the reachable states lie in a list, a component is mutual reachability by
`E_N` (`SameComp`), a fair component is `FairComp`, and a stop is a state of `N_b` with no fair
instance enabled where the stop rule holds (`IsStop`). Under `Plain` the rule is `True`
(`isStop_true_iff`). Under `WfNext` it is `¬Moves`, and a state with no move has no fair
instance enabled, so `¬Moves` alone is the stop defined above (`isStop_moves_iff`). The steps
below name the theorem of `Search.lean` that proves each.

*Proof.* (⇐) This direction does not use τ: it needs only that a step to another state
takes the instances that label it, which D20 states. Let `s` reach an end `e` inside `N_b`. Take the parent path to `s` (N1), then
the path to `e`. If `e` is a stop, stutter at `e` forever: under `Plain` no fair instance is
enabled at `e`, so `Fair_P` holds; under `WfNext` no step to another state exists either,
so `WF_vars(Next)` holds. If `e` is in a fair component `C`, follow a closed walk of `E_N`
inside `C` that visits every state of `C` and, for each fair instance enabled at every state
of `C`, an edge of `C` labelled by it (it exists by fairness of `C` and strong connectivity),
and repeat it forever (`FairComp.cycle`; `lasso_of_cycle` folds the path to `s`, the path to
`e` and that walk into a lasso). An instance not enabled everywhere in `C` is disabled infinitely
often, so weak fairness does not constrain it; the others are taken infinitely often. The
walk changes state infinitely often (`|C| ≥ 2`), so `WF_vars(Next)` holds. The behavior
reaches `s`, where the trigger and cause hold, and from there stays in `N_b`, so the goal
never holds at or after `s`; it violates D21 (`lasso_of_accepts`).

(⇒) This direction uses τ twice, marked below. Let `σ` be a behavior satisfying `F` and
`i` a position with `trig_b ∧ cause_b` at
`σ_i` and no goal at any `j ≥ i`. Then `σ_i ∈ S_G` (it is reachable) and every `σ_j`,
`j ≥ i`, is in `N_b`. Two cases, since `S_G` is finite. (a) From some point `σ` stutters at
a state `e` forever. Under `Plain`, a fair instance enabled at `e` would be enabled forever
and never taken (stuttering takes nothing: τ), against `Fair_P`, so `En(e) = ∅`; under
`WfNext`, a step from `e` to another state would violate `WF_vars(Next)`, so `¬Moves(e)`.
So `e` is a stop. (b) `σ` changes state infinitely often. Let `I` be the states visited
infinitely often and the non-stuttering steps taken infinitely often; `I` is strongly
connected within `(N_b, E_N)`, has at least two states, and lies in one component `C`. A
fair instance enabled at every state of `C` is enabled at every state of `σ` from some
point on, so `Fair_P` makes `σ` take it infinitely often, on a step inside `I ⊆ C`, and by
τ on a step that changes the state, an edge of `E_N`; so it is in `Tk(C)`, and `C` is fair. In
both cases `σ_i` reaches the end by the non-stuttering steps of `σ`, which are edges of
`E_N` (`accepts_of_behaviour`; with (⇐), `accepts_iff`, and read as D21's verdict,
`liveHolds_iff_not_accepts`). ∎

*Code.* `explore/liveness.rs::ComponentRun::liveness_search` runs `ComponentRun::avoid` per binding:
the components by iterative Tarjan (`explore/graph.rs::Adjacency::components`), the `always` and
`taken` bit sets per component, the stops, and a backward BFS from the ends over the
predecessors in `E_N` (`toward`). The binding whose failing trigger state comes first in BFS
order is chosen. For weak fairness a single pass over the maximal components suffices,
because enlarging a cycle can only add states where an instance is disabled and edges where
it is taken; strong fairness would need the recursive decomposition of Lichtenstein–Pnueli
and Emerson–Lei, which is why the design note keeps it out of scope.

*Lean.* `proofs/lean/RdraIsh/Search.lean` states the check on a system whose reachable states
lie in a list, with a component as mutual reachability by `E_N` and the stop rule as a predicate
(`True`, `¬ Moves`, or, for `StopRule::Looping`, `LoopingStop` of `Fairness.lean`: `¬ Moves` or a looping class), and proves both directions
(`accepts_iff`): the check accepts iff a behavior that satisfies `F` violates the property.
`SearchSym.lean` proves the same for the search on (state, binding) pairs of a run up to symmetry
(`oAccepts_iff`), also with the commutation only on Theorem A18's set `W` (`oAccepts_on_iff`). Neither reads the code: Tarjan's components, the bit sets and N10's cut are
read from it ([proofs/lean/README.md](../../proofs/lean/README.md#the-liveness-searches)).

*Certificate.* Every build holds the witness of each binding whose search finds no start to
the criterion above on the recorded graph, until some binding finds one
(`explore/liveness/certify.rs::ComponentRun::search_faults`). A stopped
graph searched under a deadline (`decide_liveness_until`) is the exception: it gives no `ok`,
so no certificate of one is made. The witness is what `avoid`
leaves: `comp` per state, the fair flag per component, the stops and `toward`. The checker
re-derives `N_b` from `goal_b` and reads neither `avoid`'s adjacency nor its bit sets. In
one pass over the states and one over the edges it checks six clauses:

1. `Order`: every edge of `E_N` goes from a component to one numbered no higher.
2. `FairComponent`: each component's fair flag is the one recomputed from the component's
   size, its states at or past `expanded(G)`, the fair instances enabled at all of its
   states, and the instances its edges between different states take.
3. `Stop`: each state's stop flag is the stop rule's (`Plain`, `WfNext` or `Looping`),
   with the cut at `expanded(G)`.
4. `End`: every stop and every state of a fair component has `toward ≠ NONE`.
5. `Closure`: for every edge `s → t` of `E_N`, `toward(t) ≠ NONE` implies
   `toward(s) ≠ NONE`.
6. `Start`: no state with `toward ≠ NONE` has `trig_b ∧ cause_b`.

If every clause holds, no state with `trig_b ∧ cause_b ∧ ¬goal_b` reaches an end inside
`N_b`, so on a complete `G` the property holds for `b` by N9 (⇒). To see this, let `C` be a
fair component in N9's sense, a set of mutual reachability. Along a cycle of `E_N` the
numbers never rise (clause 1) and come back to where they started, so they are constant, and
all of `C` lies in one computed component `D`. `D` has at least as many states as `C`, and
on a complete graph none of them is past the cut. Every instance enabled at all states of
`D` is enabled at all states of `C`, and every instance an edge of `C` takes is taken inside
`D`. So `D`'s recomputed flag is set, the witness's flag equals it (clause 2), and every
state of `C` has `toward ≠ NONE` (clause 4). So does every stop (clauses 3 and 4), and,
by clause 5, every state that reaches an end by edges of `E_N`. Clause 6 then leaves no
start. The proof needs no fact about Tarjan's algorithm or the backward BFS. A component
coarser than an SCC only adds states and edges, and so can only set a flag that a
counterexample's checks then reject (N11).

The checker shares with the search the run's states and edges, `holds_bound`, `triggers`,
`fair_steps` (the fair instances and where each is enabled), `expanded` and, on a reduced run, the classes' looping flags. A fault is
`LassoFault::Search`: the CLI reports a tool error for the property, prints no verdict, and
a debug or `shadow` build panics with a message that starts `shadow:`. The search on a
reduced cone with looping classes (`decide_liveness_reduced`) is checked the same way. A
counterexample is checked by N11, not by this certificate. The run up to symmetry
(`OrbitRun::decide_liveness`) holds its search on (stored state, binding) pairs to a
certificate of the same shape with two more clauses, `Moved` and `Strong`
([cones.md](./cones.md#instance-symmetry), Theorem A23 for the search, "Certificate").

**N10 (Stopped graph).** On a stopped `G`, a state at or after `expanded(G)` is never a
stop, and a component that holds one is never fair (`avoid`'s `open` and the `s < expanded`
test). Then every end found has its out-edges fully recorded, so `En`, `Moves` and `Tk` are
exact there, and the (⇐) direction of N9 goes through unchanged on the recorded edges: a
counterexample found is one of `T`. The (⇒) direction does not, so no counterexample gives
`Undecided`, and so does a search a deadline stopped before it found one
(`decide_liveness_until`): every start it does find has passed the same tests. The cut at `expanded(G)` is conservative: a stop can land at the first move of
a state, after states with no moves, and those are treated as unexpanded too.

*Proof.* Let the search on a stopped `G` accept: some `s` reaches an end `e` by edges of `E_N`
that `G` records. Each state on that path is reached in `T` by its recorded edges, since a
recorded edge is a step of `T`, and N1's parent path reaches `s`. If `e` is a stop, it is
expanded, so every move of `e` in `T` is recorded: `En(e)` and `Moves(e)` read on `G` are those
of `T`, and `e` is a stop of `T`. If `e` lies in a fair component `C` of the recorded graph,
every state of `C` is expanded. So `En` at each state of `C` is that of `T`, and the edges of
`C`, recorded steps between states of `C`, are steps of `T`. `C` is then strongly connected by
steps of `T` between goal-free states, holds at least two states, and takes every instance
enabled at all of its states. That is what N9's (⇐) uses of a fair component: it needs neither
that `C` is a maximal component of `T`'s graph nor that `T` has no other edges. So the
construction of N9's (⇐) gives a behaviour of `T` that satisfies `F` and violates the property.
It does not use τ. No Lean theorem states this, because `Search.lean` takes the graph
complete. The certificate of N9 recomputes the cut on every run: the stop flags take
`s < expanded`, and a component that holds a state at or past `expanded` has no fair flag. A
search that applies the cut otherwise is a tool error. The value of `expanded` itself is
shared with the search and read from the code. On a stopped graph the certificate's pass
leaves `Undecided`, and a counterexample is checked by N11, whose replay and fairness check
read the system's moves, not the recorded edges.

**N11 (Self-certification).** Before a native lasso prints, `decide_liveness` replays it
through the step relation (`lasso.rs::TransitionSystem::replay_lasso`: the first state must
be initial, each step and the back edge must be a move of the named action), re-evaluates
the formula on the infinite behavior it stands for (`explain_property`, `fails_at`), and
checks fairness from the moves at the lasso's states rather than from the search's data
(`unfair_loop`: the instances enabled at every loop state minus those some loop step takes
must be empty, and under `WfNext` a stutter must have no move). A failure is
`LassoFault`, printed as a tool error, never as a finding. This is runtime evidence (R): a
wrong counterexample cannot print, a wrong `ok` can. The fairness check is independent of
`avoid` in code, but both read the same `moves` and the same `fair_instance`, so a fault in
those would pass both.

**The lasso.** `ComponentRun::walk` builds the prefix (parent path), the bridge (the
`toward` pointers), and for a component a loop (`fair_loop`) that repeatedly walks inside
the component to the nearest state where an uncovered instance is disabled or the nearest
edge that takes one, and then back to the end it started from. The loop is in `N_b`, takes at
least one step to another state, and covers each fair instance (takes it, or passes a state
where it is disabled), so the lasso satisfies `F` and violates the property as the walk of
the (⇐) proof does, though it need not visit every state of the component.

**Where `ok` comes from.** `Answer::of` maps `PropertyVerdict` to the line;
`cli/src/verify/native.rs::native_property_after` orders the runs (`Plain` on the reduced
cone, then `WfNext` on the reduced graph with looping classes, then the unreduced cone, then
`WfNext` there). The two implications of D21 (an `ok` under `Plain` is one under `WfNext`;
a counterexample under `WfNext` is one under `Plain`) and the cone's own fairness are theme
(a).

### The goal on absent rows

`fails_at` and `avoid` evaluate the goal on a slot whatever its existence, so a behavior
that deletes the row meets `eventually(E.c == v)` when `v` is `c`'s base value, while
`can_reach` keeps the slot present along the path. TLC reads the printed formula the same
way, and language-reference.md and D21 state the reading. A `.present()` goal has the
presence of every bound row in its predicate, conjoined by the build
(`build/preds/temporal.rs::Builder::goal`), so the same evaluation never meets it on a
deleted row.

## Counterexamples: what is checked before printing

<!-- derived-from ../design/native-temporal-verification.md#counterexamples -->
<!-- derived-from ../formal-verification.md#what-verify-checks -->

**N16** claims that every printed counterexample replays. The table records, per check and
per kind of run, what the code does to a trace before it prints. *Replayed* means matched step by step
against `moves` from an initial state: action, parameters and successor
(`explore/orbit.rs::replays`), or action and successor, the first such move
(`trace.rs::TransitionSystem::replay`, and `lasso.rs::TransitionSystem::replay_lasso` for a lasso). *Re-evaluated* means the check is
evaluated again on the trace's last state or step. *Plain* is an unreduced run without
symmetry; *reduced* a run of a cone reduced by its independent sub-lifecycle, whose
trace is lifted by `reduce/lift.rs::TransitionSystem::lift`, which checks every lifted step
against the unreduced cone's moves in every build and returns a `ReplayError` on the first
that is not one; *symmetric* a run up to slot permutations, lifted by
`explore/orbit.rs::lift_path` (safety, `always`, deadlocks) or the lasso lift of
`explore/orbit/liveness.rs`. The shared path for stored traces is
`explore/graph.rs::ComponentRun::lifted_path` (behind `trace_to`, `trace_of` and
`trace_along_to`): it replays the stored path on the system the run explored, then lifts it. A
failure is a fault, a tool error that the run counts as such and prints without a trace:
`LiftFault` for a state rule or `after` assertion, `LassoFault` for a property, `TraceFault`
for a deadlock or `can_reach`. The exception is the `WfNext` lasso of a reduced cone, which is
spurious, not a fault, when its lift or its replay through the step relation fails; one the
semantic reference does not run is a fault (`ReducedVerdict::Fault`; the table's reduced
`eventually` row).

| Check | Plain | Reduced | Symmetric |
|---|---|---|---|
| State rule, `after` | replayed (`explore/mod.rs::ComponentRun::trace_violations`, `trace_of`; `LiftFault` carrying `LassoFault::Replay` on failure); not re-evaluated by the explorer: the violation was evaluated at admission on the same states; on a system that carries the semantic reference the reference's own rule is read on the last state (`reference_violation`, `ReplayError::Reference` otherwise) | replayed on the reduced system, then lifted step by step (`LiftFault` on failure); re-evaluated on the lifted last state, and a lifted state that no longer violates is `LiftFault` carrying `LassoFault::Satisfies` | lifted (`lift_path`), replayed on the system the run explored, lifted through the reduction when that system is reduced (`explore/orbit.rs`, `LiftFault` on either failure); re-evaluated on the lifted last state (`LassoFault::Satisfies` as in the reduced column) |
| `always` | re-evaluated on the stored path, failing at its last state, in every build (`explore/properties.rs::ComponentRun::decide_property`, `property_failure`; `PropertyVerdict::Fault` with `LassoFault::Satisfies` otherwise), then replayed (`trace_along_to`; `LassoFault::Replay` on failure) | re-evaluated on the reduced path as in the plain column, replayed on the reduced system and lifted step by step (`trace_along_to`), then re-evaluated on the lifted last state (`LassoFault::Satisfies` if it no longer fails); under `verify` that trace is not printed: a counterexample on a reduced cone reruns the unreduced cone, whose trace prints as in the plain column (`cli/src/verify/native.rs::native_property_after`; `not decided` if the rerun stops, a tool error if it is `ok`) | only on a cone the reduction leaves whole (`cli/src/verify/jobs.rs::PropertyJob::symmetric`), so no lift through a reduction is needed: lifted, replayed (`LassoFault::Replay`) and re-evaluated on the lifted path (`OrbitRun::decide_always`, `LassoFault::Satisfies`) |
| `stable`, `unchanged`, `precedes` | as `always`, plain | never reduced (`decide_property` restricts without reduction) | not run up to symmetry |
| `eventually`, `leads_to` | replayed, formula re-evaluated, fairness re-checked (N11; `LassoFault` on failure) | the reduced lasso is never printed; what prints is either the `WfNext` lasso lifted to the unreduced cone and replayed, re-evaluated and fairness-checked there (`decide_liveness_reduced`; `Spurious` otherwise, `Spurious::Fails` for a lift that fails its step checks, and a tool error, `ReducedVerdict::Fault`, for a lifted lasso the semantic reference does not run), or a lasso of the reruns on the unreduced cone (`Cone_P_Full`, then `Cone_P_WF`, which every liveness counterexample of `Cone_P_Full` asks for (`cli/src/property_cone.rs::after_plain`)); if a rerun stops, the property is `not decided` | run up to symmetry on any cone, but on a reduced cone a counterexample of that run is decided again by the plain runs and never printed (`cli/src/verify/native.rs::liveness_up_to_symmetry`); on a cone the reduction leaves whole, replayed, re-evaluated and fairness-checked after lifting (`explore/orbit/liveness.rs`, `LassoFault` on failure, `LassoFault::Unclosed` past 10,000 copies), and each lifted state from the start reads the property as the stored pair it stands for (`LassoFault::Equivariance` otherwise) |
| `can_reach` | replayed (`targets.rs::TransitionSystem::verdict`, `trace_to`; `TraceFault` on failure); the finding is not decided again on the trace | never reduced (`targets.rs::TransitionSystem::plan_cone` keeps a `can_reach` cone whole) | not run up to symmetry |
| Deadlock | replayed (`targets.rs::read_entity`, `trace_to`; `TraceFault` in the deadlock's place on failure); not decided again on the trace | `verify` reduces entity cones (`explore_targets_reduced_in`), `check` does not: replayed on the reduced system and lifted step by step (`TraceFault`); the finding is decided on the reduced graph (cones.md, Theorem A8, consequence 3) | lifted (`lift_path`), replayed, and lifted through the reduction when the cone is reduced (`explore/orbit/findings.rs::trace_to_slot`, `TraceFault` on failure) |

Three consequences.

- *What a replay catches.* A replay checks a trace against `T`, so a store that merged two
  states (N2) turns a wrong counterexample into a tool error, though not a wrong `ok`. A replay
  cannot catch a fault in the build of `T` (claim I1): it replays against `T` itself.
- *Every printed trace replays.* It replays on the system the run explored and, when that
  system is reduced or a quotient, lifts with every step checked against the unreduced cone;
  the lifts' own look-ups, the `always` checks, and the search for a class move's S path
  (`reduce/partition.rs::Succ::shortest_path`, which returns `None`, reported as the
  `ReplayError::NoMove` of that step; test
  `tests/reduce.rs::a_class_move_with_no_s_path_is_a_replay_error`) are faults when they
  fail (test `tests/reduce.rs::a_lift_from_no_initial_state_is_a_replay_error`). The
  lifted start, built from an initial S state of the start's class, is checked against the
  unreduced cone's initial states (`vouch.rs::lifted_start`, `ReplayError::NotInitial`). A reduced
  liveness counterexample whose unreduced rerun stops becomes `not decided` rather than printing
  the lifted lasso.
- *What is still unchecked or panics.* Deadlock and `can_reach` traces replay, but the
  finding is not decided again on them. Some code on a lift's way
  holds invariants of its own by release panics; the
  [claims inventory](./claims.md#panics-left-on-a-lifts-way) lists them, with the reason each
  holds or the assumption it rests on. A failure there stops the command; none can print a
  trace that does not replay. The lasso
  lift of `explore/orbit/liveness.rs` checks that an edge is the move at its place and that
  its permutation takes the move to the stored target: `Product::lift` returns
  `ReplayError::NoMove` otherwise, which `lasso` reports as `LassoFault::Replay` (test
  `explore/orbit/liveness.rs::tests::an_edge_its_permutation_does_not_explain_is_a_replay_error`).

### The lift's mechanics

The soundness of each reduction is theme (a) (`cones.md`); this section states
only what the lift computes.

- **Reduced, finite path** (`lift`). The S part of the start becomes an initial S state of
  its class; each T step is kept, and the S rises it causes are followed on the S side and carried by
  that T step rather than inserted; each class move
  becomes a shortest S path (`Succ::shortest_path`) from the current concrete S state into
  the target class, or, when there is none, the `NoMove` of that step. The S path is lifted again under an inner reduction, and, when S was
  explored up to its group `H`, first lifted to concrete S states (`OrbitRun::lift_path`).
- **Reduced, loop** (`lift_cycle`). The prefix and `c` copies of the loop are lifted for
  `c = 4, 8, …, 4,096` (`MAX_COPIES`), until the concrete state at the end of one copy
  repeats at the end of an earlier one; the lasso closes there. The lift of a copy is a
  function of the concrete state it starts from, so the copies close within as many copies
  as there are concrete states in the loop's start class; past 4,096 it gives
  `Spurious::Unclosed` and the CLI falls back to the unreduced cone.
- **Reduced, stop** (`lift_stop`). From the lifted last state, a breadth-first walk of at
  most 2^18 states (`MAX_WALK`) through S steps that keep T and `obs` finds a state with no
  move or a cycle; none gives `Spurious::NoLoop`.
- **Symmetric** (`explore/orbit.rs::lift_path`). Each stored edge is recomputed from its source as
  the first move of its action and parameters whose successor `t` canonicalizes to the
  stored target; with `σ` the permutation that takes `t` there, the concrete step is the
  move read through the accumulated `θ`, and `θ := θ ∘ σ⁻¹`. The lasso lift of
  `explore/orbit/liveness.rs` takes instead the move at the edge's place among its source's moves and
  the permutation the annotated run stored for the edge, and returns `ReplayError::NoMove`
  when they do not match the edge. A liveness loop on
  (state, binding) pairs (**N12**) closes after at most the order of the loop's composed
  permutation, capped at 10,000 copies (`explore/orbit/liveness.rs::MOST_COPIES`). **N13**:
  `lift_path` reports a stored edge that is no move of its source as `ReplayError::NoMove`,
  and so does the lasso lift of `explore/orbit/liveness.rs`; that such a failure is a tool
  error and never a printed counterexample is N16 (the table above), and what still panics on
  the way is in the [claims inventory](./claims.md#panics-left-on-a-lifts-way).

The `Twin::OrbitLiveness` twin compares the orbit search with the plain run's `avoid`
(`ComponentRun::liveness_reference`), so it tests the quotient against N9's implementation,
not N9 itself; it skips runs past 200,000 states (`explore/orbit/reference.rs::SHADOW_CAP`), as do
`Twin::OrbitRun` and `Twin::OrbitStateModels`. A `shadow` build reports each skipped call.

## Features that add no case to the verifier

<!-- derived-from ../design/counted-events.md#the-transition-system -->
<!-- derived-from ../design/counting-rules.md#native-checker -->
<!-- derived-from ../design/event-order.md#checks-and-findings -->

Raised marks, counted triggers, and counted quantifiers reach the verifier as ordinary
variables, guards and effects, so every statement above applies to them without a new
case. A raised latch or counter is a `VarKind::Raised` variable: a counter's raise and handling
are `Effect::Transition` arms, a latch is raised by an `Effect::Assign` of `true` and read by
its handler's guard, with the overflow rule an ordinary `Invariant`
(counted-events.md, "The transition system"). A counted quantifier is evaluated by `eval`
over every slot of its entity (counting-rules.md, "Native checker"). Deadlocks read view
columns only, so a mark is never a stuck value; `.fair(UC)` on a triggered use case makes
each of its variants a fair action whose enabledness reads its mark (event-order.md,
"Checks and findings").

## Related work

- Lichtenstein and Pnueli, "Checking that finite state concurrent programs satisfy their
  linear specification", POPL 1985.
- Emerson and Lei, "Modalities for model checking: branching time logic strikes back",
  Science of Computer Programming 8, 1987.
- Claessen and Sörensson, "A liveness checking algorithm that counts", FMCAD 2012.
- Zhao and Ciardo, "Symbolic CTL model checking of asynchronous systems using constrained
  saturation", ATVA 2009.

## Threats to validity

- **The step relation is trusted.** Every proof above assumes `moves_into` enumerates the
  steps of the built `T` (N1) and that the built `T` is `T_β(M)` of D13 (claim I1). The
  evidence is differential (TLC, which reads the same `TransitionSystem`, so a fault in the
  build of `T` would pass both), N1's four twins and the closure check, which on an unreduced system walks D13's definition without the guard plans and on a reduced one calls the same step uncached. A reference interpreter (`crates/rdra-ish-core/src/semref/`)
  checks I1 without reading the build's output, on a subset of the language: it explores the
  model on its own and compares initial states, reachable states, labelled edges and broken
  rules with the native run of the whole model, on the engine corpus and on random models;
  every unreduced run at the whole scope on the subset holds each printed trace and
  lasso to it and, with at most 1,024 initial states, probes the build to two steps under the caps of I1, and `verify --certify` makes the whole comparison on the user's model up to 20,000 states (I1, N11).
- **Bounded mechanical evidence.** The Kani harnesses cover widths far below 65,536 bits and no
  domain of more than 256 values; the store's bounds are pinned by the tests named in N2, not by
  Kani. `Twin::Packed` and `Twin::Seen` would detect a wrong offset but no `shadow` input is that
  wide; other shadow twins skip a call past their own caps (states, group elements or rows) or
  on a run that a limit stopped, and a `shadow` build reports each skip. The probe twins run in one CI job, on code release builds do not run.
- **Readers share code with the checks they certify.** `unfair_loop` and `avoid` both use
  the step relation (`moves`, and the edges the run stored) and `Property::fair_instance`; `explain_property` and `liveness_search` both use
  `holds_bound` and `triggers` (N11). Self-certification catches a fault in the search, not in
  these.
- **Fixed-width integers.** A value that wrapped would give a wrong verdict within the
  documented bounds, which is why the value encoding, the bit offsets of the packing, and the
  edge index are checked (N2). The narrowing casts of the lifecycle code go through the
  checked `id8` and `id32` (`narrow.rs`), which panic rather than wrap, or carry an `#[allow]` whose comment argues the bound, often a
  bound in the cast's own expression (a shift, `.min`, or `%`); `clippy::cast_possible_truncation`
  is denied in the lifecycle code outside tests (`mod.rs`), so clippy enforces this. Every build, the
  `release` profile users run included, compiles with `overflow-checks` (workspace
  `Cargo.toml`), so an arithmetic overflow panics rather than wraps. The panic prints under the
  tool-bug label `tool error: rdra-ish <version> panicked at ...` and exits 101
  (`crates/rdra-ish-cli/src/panic_report.rs`, [CLI reference](../cli-reference.md#conventions)).
- **Fairness reading.** Every liveness `ok` rests on N9's (⇒) direction, hence on
  [assumption τ](#the-fairness-model).
- **Determinism of memory stops beside other runs** rests on the reruns of N4.
- **Parts argued only in part.** That `reduce/lift.rs::lift_stop` finds a stop whenever one
  exists is not argued: past `MAX_WALK` states, or when its walk finds neither a stop nor a
  cycle, it gives `Spurious::NoLoop`, and the CLI then decides the property on the unreduced cone, so a missed
  stop costs time, not soundness. Determinism under `core-root/fasthash.rs` rests on the rule
  quoted in N2 (no table is iterated into the output) being kept by every user of `FastMap`.
  `cli/src/verify/native.rs::native_property_after` is argued only for the order of its runs
  and what it records for the comparison, and `cli/src/verify/shared.rs::Shared::up_to_symmetry`
  only for its use of `PropertyJob::symmetric`, which the N16 table cites.
