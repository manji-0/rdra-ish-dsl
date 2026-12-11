# The theory of rdra-ish's verification

This directory states what rdra-ish's verification tools decide, under which assumptions,
and on what evidence, for a reader trained in formal methods. Each document defines its
terms before it uses them, states its guarantees as propositions, and says for each one
whether it rests on a proof, a mechanical check, a differential test, a targeted test, a
run-time check, or an assumption.

This document describes main at `99eefa6a`.

It is the entry point: what the verifier guarantees, engine by engine; what those guarantees
rest on; what every run checks; the residual risks; the known limitations; and a map of the
documents. Each statement points at the row of the [claims inventory](./claims.md) that
states it with its evidence and tests. Code is cited by path and symbol, with the
abbreviations of the [claims inventory](./claims.md#how-to-read-a-row): `core/` is
`crates/rdra-ish-core/src/lifecycle/`, `cli/` is `crates/rdra-ish-cli/`, and `emit/` is
`crates/rdra-ish-emit/src/`. Any other path (`proofs/`, `scripts/`, `.github/`) is from the
repository root.

## What the verifier guarantees

A model `M` at bounds `β` denotes a transition system `T_β(M)`, defined from the model's
text in [semantics.md](./semantics.md) (D1 to D13; D24 under a scope). `verify`
decides its rules and properties and prints one verdict per line (under `--format json`, one JSON report of them, [semantics.md, D23](./semantics.md#d23)), a cone's line for the checks the cone holds and a property's line for the property (`check` reports a broken rule as an error with its counterexample, prints no line for a rule that holds, and decides no temporal property: it prints a note that names `verify`): `ok`, `counterexample` (`violated` on the lines BFS alone decides),
`not decided`, or, on the lines of the proof (`verify` proves unless `--no-prove`), `proved`, `unproved`, `out of scope`, `refuted` or `escalated`; a fault of the tool itself is `tool_error`
([semantics.md, D23](./semantics.md#d23)). Every engine reads the one system the build
returns, so every guarantee below is about that system, and is about `T_β(M)` exactly when
the build implements the definition (claim [I1](./claims.md#0-the-build)).

### The model and its system

- **The build implements the definition** for every model, bound and scope at which neither
  the whole model's build nor the scoped one reports an error (I1; the claim has no proof as
  a whole, and its open gap names where the build is known to depart). The build refuses what it cannot encode faithfully: a column domain
  of more than 256 values (`DomainTooLarge`), a state past the bits a packed state addresses
  (`StateTooWide`), and an action that writes one `(var, param)` twice
  (`ConflictingEffects`). Evidence: per-construct readings, the hand-written corpus headers,
  and a reference interpreter that rebuilds the system from the `SemanticModel` without the
  builder on a subset of the language, against which a run at the whole scope on that subset
  also probes the built system and holds the traces it prints of an unreduced system, and
  `verify --certify` compares the whole graph.
- **Readings a modeler should know.** Each is a decision, stated in the language reference
  and pinned by a test, under which every verdict is right for the model as written:
  - null in a comparison is two-valued, so `x != 3` holds on a null `x`; a lint flags
    `not` over an ordering of a nullable column (I2);
  - verification executes no referential action: `.on_delete(cascade)`, `set_null` and
    `set_default` delete the one row and leave the children, with a warning (I3);
  - a liveness goal is read on a slot whatever its existence, so deleting a row can meet a
    goal its base values satisfy; `.present()` conjoins the presence of every row the
    property binds with the goal (N9);
  - an `after` assertion does not check a step that changes nothing, as in TLA+ (N5, N18);
  - one raise runs a handler any number of times unless `.counted(k)` says otherwise
    ([semantics.md, D11](./semantics.md#d11)).

### Native BFS

The native verifier explores the graph of a cone, a reduced cone, or a quotient by
symmetry, and decides each check on that one graph, or decides a plain or reduced cone from
the reachable set of its symbolic engine ([native.md](./native.md); claims N1 to N18 and N21
to N23).

- A complete run stores exactly the reachable states, each with a shortest-path parent
  (N1); the packed store reads back every state it stores (N2); the memory charge is
  deterministic and never overflows (N3).
- Any number of threads computes the one-thread run: the same states, numbering, edges,
  findings and stop point, except for a stop by the wall-clock budget (N4, N17).
- Safety: a state rule, `always`, or `after` assertion is violated iff a stored state or move
  violates it, reported with a shortest trace (N5); `stable`, `unchanged`, `precedes`
  (N6, N7); `can_reach` on a complete graph (N8); deadlocks as D25 defines them (N14).
- Liveness under weak fairness by fair strongly connected components (N9); on a stopped
  graph only a counterexample decides (N10); up to symmetry, the same verdict as the plain
  run (N12).
- A run a cap or the budget stops gives `not decided` for the checks it leaves open, never
  `ok`; a proof (B16, at the memory limit) or the value classes (A31) may still decide its cone, and the cone's
  line says which (N15, A24). A vacuity warning never
  changes a verdict (N18).
- Every printed counterexample replays through the step relation of its run before it
  prints; one that does not is a tool error, never a counterexample (N11, N13, N16, A16).
- The symbolic engine, on unless `RDRA_ISH_SYMBOLIC=0`, decides a plain or reduced cone from
  its reachable set when it finishes the set within its budget and memory, the set passes its
  run-time certificate, no reader finds anything or gives up, and the count is within
  `--max-states`: `verify`'s entity cones and the cones of state rules and `after` assertions
  that `check`, `states` and the bound escalation run, at any count; a cone a later pass reads
  and a safety cone of `verify`'s safety pass only past the 4,294,967,295 states one BFS run
  numbers, or, for the latter, once the engine's cost guard stopped it and its explicit run
  passes 8,000,000 states; and the rewritten cone of value classes (A31) (row N22 has the full
  list); every other cone runs BFS. The
  certificate and the Lean theorems of `proofs/lean/RdraIsh/SymbolicCert.lean` give that the set holds every
  reachable state, given that a step's moves depend only on the cells its group reads and the
  theorems' hypothesis `hfill` on the two fills, neither of which the certificate checks; the set equals the reachable set because saturation builds
  the least closed set, so its count is exact, past the 4,294,967,295 states one BFS run
  numbers too (N21). Its `ok` verdicts need only the inclusion; that it misses no warning
  needs the equality, and a finding always goes to BFS, so the engine prints no trace (N22).
  Its structures are charged to `--memory` (N23). It keeps every decision it certifies, at any
  memory limit, so the outputs that can differ with the engine off are a cone, or a later
  cone, that the memory limit stops there and that gets its verdict with it on, a cone past
  4,294,967,295 states, which is `not decided` with it off, and one `closure not checked`
  note (N22).

### Cones, the reduction, and symmetry

The verifier decides most checks on a cone of influence, often reduced by an independent
sub-lifecycle and explored up to slot permutations ([cones.md](./cones.md); claims A1 to
A31).

- An exact cone decides what the whole system decides, and a trace lifts (A1). A cone that
  frees slots or leaves a raised mark out over-approximates: its `ok` is sound, and its
  counterexample counts only once a refined or exact cone vouches for it, or, for a property,
  once the whole model decides it (A2, A6, A28).
  `can_reach` cones are exact, and entity cones are exact for marks and can still free slots
  (A2, A7). An entity cone that frees slots reads the system in which the freed entity never runs
  out of slots, so a finding `T_β(M)` has only because that entity has no slot left, such as
  the warning `deadlock at the bound`, is not reported.
- A property cone decides under its own fairness by the three-run protocol (A4, A5).
- The sub-lifecycle reduction is a divergence-blind stuttering bisimulation, relative to the
  stability of its partition, which every build certifies on the explicit route (on the
  symbolic route of A30 the uniqueness of the partition stands in; the `shadow` twin of that route compares the two partitions only on an `X` that is run explicitly), and to Lemma 6, which is proved
  from per-action facts about the code (A8 to A15, A22). The proof is step by step for a flat
  reduction and a sketch for a nested one or one run up to `H`.
  `_WF` runs on a reduced cone are sound relative to the same hypotheses (A15).
- Instance symmetry is a bisimulation under the group the scan computes; leaving a class out
  costs states, never a verdict (A18 to A23).
- Bound escalation turns a counterexample at `n+1` or `n+2` instances into a failure only
  when it is a trace of the larger system, and prints the instances per entity (A25).
- An extended sub-lifecycle past 50,000 states is partitioned from the symbolic engine's
  set, where the engine and the refinement finish it (one the cost guard stops runs
  explicitly up to 4,000,000 states first), into the explicit partition's blocks, with other
  class numbers and representatives; where that partition is an identity past the TLA+ cell
  budget, the two routes can differ in whether the cone is reduced (A30).
- A safety cone that no other route decides is decided again with each choice of a column
  of an enumeration, a Bool or a nullable marker that starts at base and that only literal writes, deletes and
  choices with no `.when` set and only literal atoms read cut to one value per class; the rewritten cone is a strong
  bisimulation of the cone, so it has the cone's verdicts, and its line says that its count
  is its own (A31).
- A covered cone's `ok` is the covering cone's (A27). The memory limit bounds the BFS stores
  and the symbolic engine's structures, not the process (A26).

### Proofs with z3

`verify`, unless `--no-prove`, encodes the system for any number of rows and runs Houdini
with mined lemmas and CTI clauses ([z3.md](./z3.md); claims B1 to B18).

- The encoding over-approximates the system at every bound in the range the model builds
  at (B1). A `proved` rule holds for any number of rows and every `--int-range-max` in the
  printed range, under the printed scope (B2). The prover proves nothing from a
  premise z3 answers `unsat` for (B2).
- Initiation and consecution are checked on every candidate; `unknown` never becomes
  `proved`; mined lemmas, CTI clauses and `.lemma()` rules add nothing to the trust base
  (B4, B5, B9 to B12); a CTI is a step from a state where the rule and everything proved or
  kept hold, not necessarily a reachable one (B17).
- A cached certificate is used only after it re-checks (B15). The verdicts do not depend on
  the number of solvers (B14).
- A rule BFS refutes is not tried, and refuting it changes no other verdict; a proof can
  decide a cone stopped at the memory limit (B16). `proved` covers state rules only (B18).

### Agreement with TLC

`verify --with-tlc` prints each cone as a TLA+ module and runs TLC beside BFS
([tlc-agreement.md](./tlc-agreement.md); claims T1 to T16).

- The printed module denotes the cone's system (T1). Every check and run both engines decide
  gets the same verdict, every trace of the TLC run a cone, property or whole-model job reports replays through BFS's step relation, and a
  disagreement ends the run as `tool_error` (T2, T3, T4); a state model's witnesses and state count are compared both ways (T6, T1) and its deadlocks
  one way, a native deadlock TLC does not report being no disagreement (T6).
- The evidence that the two readings agree: the sample comparison of states, edges with
  their params, and findings (T5); the engine corpus with hand-written verdicts (T7);
  random models reduced against unreduced (T9); symmetric against plain runs (T10); batch
  JVMs against processes (T11); the scheduling knobs (T12); Kani harnesses (T13); shadow
  twins (T14); mutation runs (T15); the Int range (T16).

### The syntax

Every engine reads the model through one lexer and parser ([syntax.md](./syntax.md); claims S1
to S6), so a fault there would be shared by all of them.

- The lexer tiles its input: every byte is whitespace or in exactly one token, comment, or
  reported error, and logos agrees with a reference lexer of the declarations (S1). Parsing and
  formatting terminate without panicking on every input, and an expression nested past 256
  levels is a syntax error, so no walk of one in the syntax crate overflows the stack (S2).
- An error-free parse covers every token, and a syntax error makes every command that reads the
  model fail without a verdict (S3).
- The printer is a right inverse of the parser: a parsed AST prints to text that parses back to
  it, and `fmt` keeps the model and its comments (S4). The grammar is written down as a parsing
  expression grammar, with the side conditions the parser checks, and a test runs that text
  against the parser in both directions (S5). A legacy form is an error; for a predicate
  call the parser rewrites, the error names the call's current form (S6).

### The front end

The resolver and `build_model`, which make the `SemanticModel` every engine and the semantic
reference read ([frontend.md](./frontend.md); claims F1 to F6), are shared the same way.

- The built system does not depend on the layout of the source or the spelling of its names
  (F1). The front end returns on every input, and the build on every model without an error
  (F2).
- A reference to a name nothing declares is reported (F3), and a column a rule, a condition or
  a property reads has a variable or the build says why, a read with none stopping a build
  that reports no error (F4).
- `entity X @per(P)` builds the system of its explicit expansion, in which each parent slot has
  exactly one `X` row from the start (F5, with a Lean proof of the second part), and a bare
  name that several kinds share resolves by the kind of its slot (F6).

## Trust base and assumptions

<a id="trust-base"></a>

The guarantees above hold given these components and assumptions, none of which the project
verifies:

- **z3** answers `unsat` only for unsatisfiable queries (H1), the SMT text the prover prints
  means the `Expr` it was built from (H2), and z3 prints each command's output in the order of
  the commands, which is all that H4 (the prover takes each answer for the check that asked
  it) rests on once the answer reader has checked the pairing on the run
  ([z3.md](./z3.md#the-answer-reader)); z3 5.1.0 is deterministic under a fixed resource limit
  (B13, B15). Every (b) row assumes H1, H2 and that output order. In CI, cvc5 1.4.0 answers
  every query of the samples' and the corpus's proofs again and must agree with z3 on each
  that both decide ([z3.md](./z3.md#a-second-solver-in-ci)), so on those queries H1 becomes
  "z3 and cvc5 are not wrong the same way"; users' queries and the meaning of the printed text
  (H2) stay assumed.
- **TLC** (1.7.4, 1.8.0) and the JVM are correct. Every (d) row that compares with TLC
  assumes it (T8, T10, T13 and T14 check the native checker alone); CI runs the
  devShell's 1.8.0 pre-release on JDK 25.
- **The build** returns `T_β(M)` (I1). It is shared by every engine, together with the
  parser, `build_model`, the choice of a cone, the staging of a property cone's runs, the
  quotient tables of a reduced cone, and `TlaNames`. The parser's own guarantees, and the
  libraries it rests on (logos, chumsky), are S1 to S6 of [syntax.md](./syntax.md); the front
  end's are F1 to F6 of [frontend.md](./frontend.md).
- **Paper arguments** that are sketches, not proofs: the nested case of the reduction (A8),
  the per-construct argument for the TLA+ printer (T1), the theorems marked `P-sketch` in the
  [summary by evidence class](./claims.md#summary-by-evidence-class).
- **Lean** (4.36.0, its kernel and the three standard axioms) for the Lean proofs that the
  evidence of A8, A9, A10, A11, A12, A15, A18, A20, A21, A23, A29, A31, N9, N19, N20, N21 and F5 cites, and for the deep embedding that I1's comparison reads ([proofs/lean](../../proofs/lean/README.md)).
- **Kani** and the Rust compiler. Every build, release included, compiles with overflow
  checks (the `release` profile of the workspace `Cargo.toml`), so a fixed-width integer that
  wraps panics instead.

## What every run checks

<a id="run-time-checks"></a>

Every run, in every build:

- replays every printed counterexample through the step relation of the system it is about,
  and reports one that does not replay as a tool error (N16); the lifts' own look-ups are
  faults too (A16, N13), but for a lasso of a reduced cone: one whose lift fails, or whose lifted lasso does not replay through the cone's step relation, does not fail the property, or fails the fairness check, is spurious and is
  not printed, and the property is decided on the unreduced cone with no tool error in a
  release build (A16); the trace `refines` prints to a failure is not a counterexample in this
  sense and is not replayed (N19);
- refuses, at build time, a column domain past a byte (`DomainTooLarge`), a state past the
  packed width (`StateTooWide`), and an action that writes one slot twice, or writes a column of a row it deletes (D8), or has two params
  that can bind one slot and write one var there with values that can differ
  (`ConflictingEffects`) (I1, N2, T1);
- checks, at build time, that every action is in the slot syntax the Lean proofs take
  (`WF`, `Built`), and stops as a tool error when one is not (`core/build/syntax.rs`, A8,
  A18);
- on a model in the semantic reference's subset, built at the whole scope with no error and
  no clock, probes the built system against the reference interpreter, which reads the model
  without the builder: the initial states and the steps from them and from up to 64 of their
  successors, while the moves compared stay under 4,096, must be the reference's, or the build stops as a tool error (a system of more
  than 1,024 initial states is not probed); and holds every
  trace and lasso a run of an unreduced system prints, on a cone after projection, to the
  reference's initial states, steps and rules, a trace that fails being a tool error
  (`core/refcheck.rs`, I1, N11). `verify --certify` compares the whole graph of the system and
  of each cone of an entity, a state rule or an `after` assertion (`target_cone`) that is exact, when the whole model's graph has at most 20,000 states, at about twice the cost of those runs (I1);
- checks every cone `target_cone`, `property_cone` and `exact_target_cone` return against
  what Theorems A1 and A2 need (closed, holding its seed, and exact where its use needs it)
  and decides on the whole system when one fails, and checks every restriction to a cone a verdict reads (`restrict_to`)
  against what Definition 2 lets it drop, stopping the run as a tool error when one does not
  (`core/cone_check.rs`, A1); the cones of `recheck_on`'s rounds before its exact one meet the second
  check only, and the miner's restriction of its cones and the restrictions that make the havoc
  systems and the extended sub-lifecycle (all through `restrict_to_mapped`) do not meet the second;
- holds each write the effects of a step make to the state bytes of its action's `Wr(a)`, through
  `core/explore/successor.rs::Successor`, the only handle through which `each_successor` can write
  the successor, and stops as a tool error on a write outside them; the S part that a reduced
  cone's rise or class move writes into a successor (`Reduction::write`) does not pass it (A1, B6);
- holds every growth of a run's state table to the indices it was to refile, and stops the
  run as a tool error at a growth that left one out (`core/explore/table.rs::check_grown`, N2);
- holds every edge number, and every start of an adjacency list over edges or over pairs of
  a state and a binding, in a `u64` once one passes `u32::MAX` rather than wrapping it
  (`core/explore/edges.rs::EdgeNums`, `core/offsets.rs::Offsets`, N1);
- checks the split of a reduced cone against Lemma 5 and the counted rule, with the
  topological order of each input's write graph as the witness that the graph has no cycle
  (`core/reduce/lemma5.rs::split_faults`, A8, A10, A12, A3) and the extended sub-lifecycle against
  the syntactic fields of `Lemma6Hyp` and its initial states
  (`core/reduce/lemma6hyp.rs::lemma6_faults`, A8, A11), and decides the cone unreduced on a
  fault;
- checks each `FoldKey::Param` fold's bit whose read projection has at most 2^16 points at
  every point of it against the bit Lemma 6's step (a) defines (`Lemma6Hyp.exact`), and each
  group of folds sharing a bit for the bit's width (`core/reduce/exact.rs::exact_faults`, A8,
  A11), and decides the cone unreduced on a fault;
- on a partition the explicit route computes, checks every rise edge of the explored run of
  the extended sub-lifecycle: each raw input
  byte the rise changes moves along an edge of that input's write graph in the cone
  (`core/reduce/hypotheses.rs::rise_faults`, A10), and decides the cone unreduced on a fault. One
  fault of the rise table is not among those: two rises of a class's representative to the
  same input bytes that enter different classes fail an `assert!` of
  `core/reduce/partition.rs::Classes::of_graph` in every build before `rise_faults` is read, a
  panic with no verdict, where the symbolic route of A30 decides the cone unreduced with a
  warning (A8);
- certifies the stability of the partition the explicit route computes and falls back to the sweeps'
  partition when the certificate fails, which it certifies the same way and by a marking of
  its own, or decides the cone unreduced (`core/reduce/partition/certificate.rs::stable`, its twin
  `core/reduce/partition/reference.rs::stable`, `::marking_splits_nothing`, A8, A9);
- lifts a reduced trace only through an extended sub-lifecycle that rebuilds as it was
  built (`Extended::rebuild_checked`, N16);
- holds the search of each binding of a liveness property that finds no counterexample, until a binding finds one, to N9's criterion
  on the recorded graph (its components, fair flags, stops and backward walk, with `N`
  re-derived from the goal), and gives the property `tool_error` when the witness fails, so no `ok`
  or `not decided` prints for it (`core/explore/liveness/certify.rs::ComponentRun::search_faults`, N9,
  N10), and, up to instance symmetry, holds the search on (stored state, binding) pairs to
  the criterion of Theorem A23 for the search in the same way, with each pair edge read
  through the run's permutation tables, which it checks too, and each component whose fair
  flag is off checked to be strongly connected
  (`core/explore/orbit/liveness/certify.rs::Product::search_faults`, A23);
- before the symbolic engine decides a cone from its set `R`, checks that every initial state
  is in `R`, that `R` is closed under every learned move, and that every projection of `R`
  onto a group's read cells was asked of the move generator and passed the two-fill check,
  and, for an action of a reduced cone learned split from its class part, that its relation is
  the join of its raw moves and that part and that no state of `R` moves to a key and written
  values the rise table lacks, and runs the cone with BFS when one fails (`core/symbolic/certify.rs::certify`, N21); a cone so
  decided takes this certificate in place of the closure check below (`ClosureSkip::Set`);
- under `verify`, holds every complete run a safety cone's verdict is read from (`BfsCone::of`: the cone's
  run, or the run of its value-classes rewrite, A31), plain or reduced and not up to symmetry, of at
  most 2^20 states and 2^24 moves and with no violation that failed to lift (a tool error), to a
  closure check on its stored states alone: every
  initial state is stored, every successor of every stored state, computed again (on an
  unreduced system from the bindings and guards as D13 states them, not the guard plans), is
  stored, no state is stored twice, and no stored state or move from one breaks a rule or
  `after` assertion the run passed, with membership read in a hash set of the unpacked states
  and not in the run's table; a fault is `error[ClosureFault]` and ends the run
  `tool_error`, and a run past the cap says `closure not checked` on its cone line; the check
  meets no other run: not the rounds that decide a check again on its refined or exact cone
  (`core/targets.rs::recheck_on`), not a run made for an `always`, `stable`, `unchanged` or
  `precedes` property (`native_property`, `decide_property`), whose predicate it never
  evaluates, and not the bound escalation's runs
  (`core/explore/closure.rs::ComponentRun::closure`, called from `cli/src/verify/bfs.rs` alone, N1, N5, stage 1 of
  [positive-verdicts.md](../design/positive-verdicts.md));
- checks, up to symmetry, that a liveness property's trigger reads the same on every initial
  state and its canonical form, with the binding moved, and the cause and the goal where the
  trigger holds; and on every state of a lifted lasso from its start against the stored
  state it stands for, with one concrete binding along it, the property being `tool_error` on a
  fault (`Product::initial_faults`, `::lasso_faults`, part of (LiveEqui), A23);
- checks, up to symmetry, that the permutation every canonical form reports is an element of
  `G_s`, and stores a state that fails as itself, counted as cut (`core/explore/symmetry/canon.rs::perm_fault`,
  A21);
- refuses to prove anything from a premise (the declarations and the initial states) that z3
  answers `unsat` for (`core/prove/mod.rs::premise`, B2);
- reads each z3 answer for the check that asked it: every batch sent to z3 ends in an echo of
  its own number, a line is taken only for the batch whose marker follows it, a check's
  batch must print exactly one answer and a batch that asks for nothing no line, and any
  fault ends the session and fails the run as `z3 failed` (`core/prove/solver.rs::read_batch`,
  `::answer`, H4, B12);
- on every proof that proves a rule or keeps a lemma (`verify` proves unless `--no-prove`),
  checks each comparison the encoding states against the native one at the run's bounds
  (`core/prove/encode/compare_tv.rs`), and evaluates the declarations, initial states and steps
  it sent z3 on native states and steps of the system at one instance per entity, where the
  proof has such a system, unreduced and with no more initial states than the cap, to read, expanding no state once 20,000 moves are checked (the cap; 1,000,000 in a test build or under `RDRA_ISH_CHECK_LEMMAS=1`) (`core/prove/encode/step_tv.rs`), so that an encoding that loses a native step
  there proves nothing and the run is a tool error (B1);
- on every such proof, holds the kept set K, every proved rule and every kept lemma, to the
  states the explorer reached: natively on the states the miner's runs stored at the run's
  bounds and at one instance (`core/prove/explored.rs::kept_faults`, up to 2^22 evaluations), and
  as encoded, by the ground evaluator `eval_in`, on every state the one-instance step check
  reaches (`core/prove/encode/step_tv.rs`, up to 2^18 evaluations), and, at one instance per entity and without
  z3, holds K's inductiveness to the native step on every state where K holds, reached or not,
  sliced per action (`core/prove/encode/inductive_tv.rs`, up to 2^24 partial assignments, and only for an unreduced
  one-instance system of at most 2^16 initial states); a state
  that breaks a formula of K, or a step the encoding admits that leaves K, makes the proof
  prove nothing and the run a tool error, and a proof with a formula of K that these checks read on no state decides no
  cone BFS left open at the memory limit, whose line then says why (B16);
- uses a cached certificate only after it re-checks (B15);
- checks every TLA+ module it prints, which `verify` does with or without TLC: its names
  must be injective and total over what it prints (`TlaNames::faults`), and a reduced
  cone's class tables must read back from the printed text as the `Reduction`'s
  (`emit/tla/tables.rs::faults`); a module that fails gets `ASSUME FALSE`, `verify` prints
  `error[TlaPrintFault]` for it, ends `tool_error` and starts no TLC run of it, and `export`
  writes nothing (T1);
- with TLC, replays every trace of the TLC run each cone, property or whole-model job reports through BFS's step relation (a state model's run is read without its traces, T2), and holds TLC's count
  of distinct states on each state-model module, reduced or not, to BFS's wherever TLC
  counts them, a difference being an engine disagreement (T1).

The internal invariants left as `expect`s and `panic!`s on a lift's way stop the run and
print no wrong trace; they are listed, with the reason each holds, in
[claims.md, "Panics left on a lift's way"](./claims.md#panics-left-on-a-lifts-way).

## Residual risks

<a id="conclusion"></a>

<!-- derived-from ./tlc-agreement.md#residual-risk -->

Two residual risks outweigh the rest. They are the first two items of
[tlc-agreement.md, "Residual risk"](./tlc-agreement.md#residual-risk), and the other theme
documents arrive at them from their own side.

1. **Common-mode faults.** The builder (I1), the choice of a cone, the staging of a property
   cone's runs, the quotient tables of a reduced cone, and the names that map native states
   to TLA+ ones (`TlaNames`) are read by both engines, so a fault in any of them moves the
   native verifier and TLC alike, and agreement with TLC cannot show it. Every print holds
   the printed quotient tables to the `Reduction` and checks that `TlaNames` is injective
   and total (T1), so of those two a wrong `Reduction` and a renaming the printer and the
   decoder share remain. A fault of the
   prover's encoding that no sample or corpus case exercises is not common-mode, but no
   comparison of a proof with BFS meets it either. The reference interpreter checks the
   builder without reading its output, on a subset of the language, and checks z3's
   `proved` at `m + 1` and `m + 3` (I1, B1). The subset holds single-entity writes, keys
   with their owners, delete guards and key rules, a child and its parent written in one
   step, guards on related rows, quantifiers, `chooses` and variations, copies from a row the
   step writes or its key's parent, split use cases, `.along` guards and `after` assertions. Among
   what it leaves out are APIs (`invokes`), triggers, `@unique`, `@derived`, `drives`, a `.role` on a `holds` body, a quantifier, a copy, an addition or an `.along` path (a key named by `relate(...).role(...)` is in the subset), multi-entity rules, the clock, links, a
   copy from another row, N:M keys and `@soft_delete` (the Evidence cell of row I1 has the list), and with them every large sample: of `samples/`
   only some files of `formal-verification`, the one of `formal-verification-fail`, and the first four steps of `incremental-order` are in it. On that subset every unreduced run at the whole scope holds every
   printed trace and
   lasso to it and, with at most 1,024
   initial states, probes the built system against it on the steps from them and from up to 64 of their successors, under 4,096 moves, and `verify --certify` compares the whole graph of the system and of each
   cone of an entity, a state rule or an `after` assertion that is exact, when the whole model's graph has at most 20,000 states. Under `--certify`, on the subset and within that cap,
   the builder and the cone's restriction are held to a second reading of the model; the
   parser, `build_model`, the rule names, the key facts `analysis::fk` writes, the transaction
   groups of `crates/rdra-ish-core/src/tx.rs`, which Int
   columns are numbers, the slots and Int
   range per entity, and the reading of a native state by its vars' names and `Domain`'s
   encoding stay common-mode there too. Without `--certify`, a builder fault three or more
   steps from the initial states that no printed trace takes is not seen. Every run checks each cone the cone builders
   return against what Theorems A1 and A2 need of it, not against a second choice: the cone is closed, holds
   its seed and is exact where its use needs it, and the restriction of a cone a verdict reads
   (`restrict_to`) drops only what Definition 2 lists (A1). The cones of the rounds of `core/targets.rs::recheck_on`
   before its exact one come from `cone` directly, so only the restriction check meets them. The miner restricts its cones
   without that last check (`core/prove/mine.rs::mine` calls `restrict_to_mapped`); its runs give
   the candidates (B9) and the states the kept set is held to (item 2). The havoc systems
   (`core/havoc.rs::havoc_part`) and the extended sub-lifecycle (`core/reduce/extended.rs::Extended::build`)
   are restricted through `restrict_to_mapped` too, to sets that are not cones, and are held to
   checks of their own (`havoc_faults`, A29; `lemma6_faults`, A11). The check of the cones shares the actions' read and write sets
   (`plain_reads`, `mark_reads`, `copy_reads`, `action_writes`, `pred_reads`) with the
   choice, so a fault in those is still common-mode. Outside the interpreter's subset, and
   for those sets, the property-cone ladder and that shared renaming, only hand-written
   expectations, such as the engine corpus's `expect` lines, see such a fault, and only on the
   models they name (T7); a wrong `Reduction` is also seen by the random models run reduced
   against unreduced (T9) and by the run-time checks of the split and the partition (A8 to A12).
2. **No run-time check of an `ok` or a `proved` as such.** A counterexample is checked
   before it prints (N16); a `proved` and a safety `ok` only in part. A `proved` is held to
   the states in hand: every formula of the kept set K (the proved rules and the kept lemmas)
   must hold on the states the miner's runs stored, natively, and, as encoded, by `eval_in`
   on every state the one-instance step check reaches; and only a proof whose every formula of K was read on
   some state decides a cone stopped at the memory limit (`core/prove/explored.rs`,
   `core/prove/encode/step_tv.rs`, B16). That shows no formula of K false on a state those checks read,
   under their caps. At one instance per entity K is also held inductive on every state where it holds,
   reached or not, where the enumeration of `core/prove/encode/inductive_tv.rs` runs (an unreduced system of at
   most 2^16 initial states), finishes under its cap and finds no move that escapes the encoding. Past one instance it does not show K inductive: a `proved` that is wrong only at more
   rows than one instance, or at one instance where the enumeration did not run or finish or met an escape, still rests on z3's
   `unsat` answers and the encoding (H1, B1, B2). A safety `ok`
   read from a complete run of a safety cone or of its value-classes rewrite, plain or reduced and not up to symmetry, of at most 2^20 states and
   2^24 moves, is: every such run of `verify` holds its stored states to a closure check that reads neither
   the run's state table nor its workers' moves (every initial state and every recomputed
   successor stored, no state stored twice, every rule and `after` assertion the run passed
   evaluated again; `core/explore/closure.rs`, N1, N5). That check shares the built system, `eval`
   and, on a reduced cone, the reduced step with the run, so a fault in those still passes
   it, and it says nothing of the reduction's soundness, of a run up to symmetry or past its
   cap (whose cone line says `closure not checked`), of a covered cone, of a cone decided
   by its havoc systems or by proof, of a check decided `ok` again on its refined or exact cone
   (`recheck_on`) or by the bound escalation, of whether the value-classes rewrite keeps the cone's
   verdicts (A31), or of an `always`, `stable`, `unchanged` or `precedes` property ([positive-verdicts.md](../design/positive-verdicts.md)). A safety `ok` of a cone
   the symbolic engine decides is held to the set's certificate instead, which shares the move
   generator and the groups' read cells with the engine and does not check that a step reads
   only those cells (N21). A liveness `ok` of a plain
   run is: every run holds the search's witness to N9's criterion on the recorded graph. That
   check shares the run's states and edges, the goal, trigger and cause predicates, and the
   fair instances with the search, so a fault in those still passes it. Up to instance
   symmetry the run holds the search on (stored state, binding) pairs to the criterion of
   Theorem A23 for the search the same way. That check also shares the permutation stored per
   edge, whose image of the edge's successor no release run checks off a counterexample, and
   (LiveEqui), which the run checks only on the initial states and a lasso's states. The
   causes of a wrong one that
   are known are refused or checked in every run (see
   [What every run checks](#what-every-run-checks)). A fault of another kind that gives a
   wrong `ok` or `proved` passes unnoticed in the run, but for a `proved` that a state the kept-set checks read
   shows false, that the enumeration at one instance shows not inductive, or that rests on an
   encoding that loses a native step at one instance on the moves the proof's step check
   reaches. The evidence against it is offline:
   the corpus, the reference interpreter, and the differential tests, which run with overflow
   checks as every build does. A wrong `proved` that no reached state shows can also make a
   cone stopped at the memory limit print `ok` (B16).

## Known limitations

<a id="open-problems"></a>

<!-- derived-from ./claims.md -->

Each item is open at this commit. There is one bullet per row of the
[claims inventory](./claims.md) whose Open gap is not empty, led by that row's ID, and it
summarises that gap, at times with a fact from the row's other cells; the row has the full statement. A test in `cli/tests/export_gate.rs` fails when a row with a
gap has no bullet here, or a bullet names a row without one. The two bullets under "Process"
lead with no row ID: they are about the repository, not a claim. The list is what has been found,
not a bound on what exists.

**The build and the language**

- **I1.** The build departs from the definitions in two places the reference does not read
  (it refuses `invokes`): where two API groups of a split use case write one entity, a later
  step binds a fresh row of it beside the run's row, the entity gets a run mark per earlier
  group, and a later step binds one of the run's rows per such group, under one mark guard and
  not held distinct, so one run can take its last step once per row (D2, D7, D10); and a direct `creates` or `deletes` of an
  entity an invoked API also writes is dropped without a diagnostic (D4, D8).
  Outside the reference interpreter's subset, or past its 20,000 states, and for the
  verdicts of properties outside the generated models Lean decides, only hand-written expectations such as the corpus headers check
  model to `T`, on the models they name. On the subset a user's run at the whole scope checks the build on the steps from the
  initial states and from up to 64 of their successors, under 4,096 moves, only, and probes nothing past 1,024 initial states, unless
  `--certify`, which compares nothing past 20,000
  states; a run under a scope flag carries no reference, so it is neither probed nor compared
  by `--certify`, and its traces are not held to the reference; the traces of a reduced run are not held to the reference. The reference and its
  comparison share the parser, `build_model`, the rule names, the key facts, the transaction
  groups and their order, which Int
  columns are numbers, and the slots and Int range per entity, and read a native state by
  the vars' names and
  `Domain`'s encoding. semantics.md takes which models are well-formed from the code's list
  of error diagnostics. For a one-step use case that an event triggers and that raises an
  event, the build departs from D11 by the order in which it takes the handlers the scope
  keeps, which the ids of the tracked events with a candidate, and among the handlers of one
  such event the use cases' ids, give ([semantics.md, D11](./semantics.md#d11)): one that
  two or more such events trigger raises from its last `_by_<Ev>` copy alone when the build
  made the copies before it applied the raise, and the other copies raise nothing; one with
  a `Triggered` row of a mark entity of the event it raises sets the latch on that row or
  not, and a restriction to a cone that keeps the latch and drops the row's parameter panics, a tool error with no verdict;
  and a counted edge whose raiser has such a row is refused (`UncountedTrigger`) or counts, so renaming an
  event or a use case can turn that build error into a verdict. A scope takes
  handlers out of that order, so a scoped run can print an `ok`, or a deadlock, that
  `T_β(M, σ)` does not give where the whole run is right. A scoped build also makes a latch
  or a counter only for a handler the scope keeps (a latch only left-out handlers read is not
  made, and a left-out handler's counted edge has no counter and no `EventOverflow` rule), so
  its variables are not those of `T_β(M, σ)`, a scoped run does not decide that rule (it
  prints `OK` where the whole run breaks the rule by a trace with no step of the left-out
  handler, a trace of `T_β(M, σ)`), and a lemma that reads such a latch
  (`E.raised(Ev)`) is the build error `NoSuchMark` under the scope and no error in the whole
  build. The reference reads no model with `triggers`, so
  neither the probe nor `--certify` sees any of this. A scoped build can also report no
  error where the whole build reports one (an error of a left-out use case's actions, which it
  does not build, or `UncountedTrigger` for a left-out raiser); no
  `T_β(M, σ)` is defined then, and the run still prints verdicts in the selected scope.
- **I2.** No sample or corpus model draws the `negated-order-admits-null` warning.
- **I3.** Verification executes no referential action, while the SQL export writes
  `ON DELETE CASCADE` / `SET NULL` / `SET DEFAULT`, so a rule over the children can be `ok`
  in the model and broken against that database; executing them is the owner's call.

**Cones, the reduction, and symmetry**

- **A1.** A release build checks each write a step makes against `Wr(a)`, not the whole
  step: that the successor starts as the pre-state and that `Successor` writes only what it
  checks is read; debug and `shadow` builds compare whole steps on BFS's move path only, and no
  build compares whole the successors the closure check and the scan make. No Kani harness
  proves that a step changes only `Wr(a)`.
- **A2.** The check of a counterexample's free triggers shares `pred_reads`, the look-up of
  a step's action by name and the use case's name with the list it checks. That a trace with
  no free trigger lifts step for step is Corollary A28′'s proof, not a check. That every caller
  that reads `Trace::vouched` annotates the trace first is a reading of the code. No walked
  sample or corpus model has a check whose cone counterexample runs a use case without its
  event.
- **A5.** Parts 1 and 3 rest on A8 and A15: on a nested reduction or one run up to `H` on
  their sketched part, and on a flat one on the facts of `Lemma6Hyp` read from the code (A8).
- **A6.** Rests on A8: its nested case and the run up to `H` are sketched, and its flat case rests on the facts of
  `Lemma6Hyp` read from the code.
- **A8.** Lemma 6 is proved from the sixteen fields of `Lemma6Hyp`, and one of them,
  `exact`, is read from the code for a `Param` fold whose read projection is past 2^16 points
  and for node folds (A11), and where it is checked the check shares `eval` and the folds'
  reads with the code; for node folds
  `folded_names`, `other_names` and `eff_names` are read too, and the check's tie of `cover` to `X`
  counts guards rather than matching each one, and ties an action merged into the first of
  its bit group to no action of `X`, which is read from the merge. Over the slot syntax Lean derives the other
  fields from models of `fold_of`, the folds `split_with` keeps and the conjuncts
  `restrict_to` keeps; that the code's functions are those models is read, and the model of
  `fold_of` leaves out copy guards and which folds `fold_initial` keeps. That the code's actions
  are the slot syntax over which `local_`, `shape` and `new_writes` are proved is checked
  in every build for `WF` and `Built`, and decided by a checker proved sound in Lean on the
  systems of the samples and the corpus, in CI only, through a dump whose renaming into the
  Lean syntax (`core/build/syntax_dump.rs`, run by `scripts/check-lean-syntax.sh`) is read; that `candidate_slots` filters by role before
  any guard, and takes the lowest absent slot for `New`, and that `each_successor` executes
  the syntax as the Lean semantics does, are read.
  The Lean model has one bit per fold, no node fold, and the cone's parameter positions;
  cones.md argues those parts on paper. The nested case (the
  induction over the depth, the outer representative and class moves read on the inner run)
  and a run of `S` up to `H` are sketched. Lemma 6 is checked step by step only on the cones the tests explore unreduced,
  with code the check shares. TLC checks the reduction step by step on the corpus's reduced
  cones only, one way (`C ⇒ R`), without fairness. Of the locality Lemma 5 and 6 assume
  (`Local`), Kani proves only that a predicate reads its `pred_reads`, for shapes of depth 1;
  the split of an action's guards between `plain_reads`, `mark_reads` and `copy_reads`, and
  that a step writes only `Wr(a)` and writes a function of `Rd(a) ∪ Wr(a)`, have no harness.
  A cone reduced by a partition the symbolic route reads off the engine's set (A30) has neither
  the stability certificate nor `rise_faults`: it rests on A30's argument, a sketch, and where
  the route itself gives the classes the twin `symbolic_partition` compares nothing.
- **A10.** Rests on A8 (its nested case and the run up to `H` are sketched; its flat case rests on the facts read
  from the code). That the guards give `Pre` at each step is read from the code; every run
  checks its consequence on the rises it explores (each raw input byte moves along an edge of
  its write graph) and the order of each input's graph, but not on silent steps, on an unobserved `S`, on the
  bits, or for `s_cycles` (A15). The write-graph model of `monotone_vars` is not joined to the
  action model of Lemma 5. On the symbolic route of A30, `rise_faults` does not run.
- **A11.** The fold equivalence (`Lemma6Hyp.exact`) is checked at run time for every
  `Param` fold whose read projection has at most 2^16 points (`core/reduce/exact.rs`); past that, and for node folds, it is
  read from `fold_of` and `holds_fast`, with Kani proofs for the harnesses' folds at small
  bounds (`core/reduce/fold.rs::proofs`) and the fold tests' models otherwise; node folds and bit
  groups are argued on paper, outside the Lean model; the nested case and the run up to `H`
  are sketched (A8).
- **A13.** No test makes `reduced_with` reject a reduction past the TLA+ cell budget; that
  rejection is read from the code only.
- **A14.** No test targets the cone of its own that a dropped check gets.
- **A15.** Relative to A8's hypotheses (A8 lists the facts of `Lemma6Hyp` read from the
  code). The nested case and the run up to `H` (Definition 5's cases 2 and 3) and case 4's reading of the one
  unobserved class as the partition by input bytes are sketched.
- **A16.** No test reaches these look-up faults of the lift (a class with no initial S state,
  an S path up to `H` that starts elsewhere, a rise or a target with no block, an S action
  that is not the cone's, `Rebuilt`, `Length`). The test of the lifted start restates the initial-state
  definition. A lasso whose lift fails, this check included, is spurious, and the property is decided on the
  unreduced cone with no tool error in a release build. The panics left on a lift's way stop the run.
- **A18.** No Kani harness proves the canonical form invariant under the group; it rests on an
  exhaustive unit test and the `Canonical` twin. The `core/explore/symmetry/g6.rs` test has no `always` or
  `unchanged`. The build checks `WF` and the builder's two facts on the whole system, and a
  cone keeps them by the restriction's check (A1), not by a check of its own. A checker proved
  sound in Lean decides `WF`, `Built` and `Hyp` on the systems of the samples and the corpus
  and on their cones, each with its own group (not `G_T` or `H`), in CI only, and leaves out
  the predicates that read an existence as a slot term; on users' models every group is
  held to (G1)–(G4) and (G6) by a run-time check written from their statement
  (`core/explore/symmetry/spec.rs`), which is a second reading, not a proof. The extended sub-lifecycle's
  `Earlier { step: 0 }` parameters carry no run-mark conjunct. The Lean model's steps have
  action guards only; a predicate outside guards keeps its value under `G_s` where its rows
  are not absent (`check_inv`), and that the evaluators read it only there is read from the
  code. `a18_holds_iff` takes the invariant's invariance as a hypothesis. The model reads effects in list order, where
  `each_successor` applies the deletes and then the choices last; it has no owner
  `Transition`, no data domain sizes and no `null` data values, and covers neither the reduced
  cone nor the extended sub-lifecycle (A22). That the model's `act` is `Group::apply` is checked on
  sampled states only, and that its effects are `each_successor` is read from the code. The Lean model's `G6` forbids
  every guard read of a `New` row's owner, where the scan forbids it only when the parent's
  class moves; the remaining case is a paper step. The least BFS depth of each class is proved
  over the quotient (`a18_depth`); that `core/explore/bfs.rs` stores the quotient by depth is read.
- **A20.** Whether each symmetry rule is needed is open: eleven reasons have no
  witness of their own: the seven of `Reduced` and four of the six of `Observed`; the snapshot
  shows only that dropping one changes which entities a cone's group leaves out.
- **A21.** Deadlocks past the branch cap rest on the entity-cone findings of A23, which have no
  theorem. That `Canon::canonical` chooses its member of the orbit as a function of the state
  is read from the code; no Kani harness over it finished in minutes. A release build does
  not check that the form is the state under the permutation it checks. The line of a property
  run up to symmetry has no note of the states cut.
- **A23.** The entity-cone findings up to symmetry have no theorem: that the deadlock criterion
  reads the same on a (state, slot) pair and its image is not derived. The orbit run's search
  is proved by its acceptance criterion and checked against it on every run, but the checker
  shares with it the stored edges, `is_real` as `t ≠ r`, the permutation stored per edge,
  the lists of enabled instances and the value of `expanded`, which are read from the code,
  as are the choice of binding and start and the lasso the code builds. (LiveEqui), that the
  trigger and goal read the same on a state and its image, is checked on the initial states
  and the states of a printed lasso only, and argued on paper elsewhere. The orbit search on a
  reduced cone and A22's run up to `H` are not modelled.
- **A24.** That a counterexample a cap-stopped safety cone finds is real has no test.
- **A26.** The memory limit does not bound the process: a run's resident memory can pass
  `--memory` by the memory explicit BFS holds outside its stores (#237).
- **A28.** No test lifts a trace of a cone that frees slots to the larger bound; the lift is
  the proof's.
- **A29.** (H5), that an effect's value on `W` reads only its variable, is read from the code.
  A safety `ok` the havoc systems decide has no closure check (T8). A counterexample of a havoc system is not replayed on the cone, so a check it leaves open
  costs its runs on top of the cone's. A vacuity warning of a check the havoc split decides is
  read off the havoc system, so one the cone's run would print can be missing.
- **A30.** The symbolic partition's stability check is the last round of the refinement's own
  code, and the per-edge checks of the explicit route (`stable`, `rise_faults`, `loop_faults`,
  the Lean-checked checker) do not run on it. At their `// expect` flags clinic-ops, food-permit-ops
  and oidc-auth take the route for some extended sub-lifecycles, which the per-edge checks
  then do not check. A lift through it runs the sub-lifecycle explicitly, which does not finish at 10^9
  states or more. Where the route itself gives the classes, the `symbolic_partition` twin
  compares nothing; only the reads of the class moves and of the loop marks have references
  there.
- **A31.** That `core/classes.rs` checks the hypotheses of `proofs/lean/RdraIsh/Lump.lean` is read from the code. No test
  sends a rewritten cone past the cost cap.

**Proofs with z3**

- **B1.** Every proof that proves a rule or keeps a lemma checks `Enc::compare` against `core/expr.rs::compare` at the run's bounds
  only, and, where it has an unreduced system at one instance to read, the rest of the encoding against the native step there on up to
  20,000 moves only on users' runs (1,000,000 in a test build or under
  `RDRA_ISH_CHECK_LEMMAS=1`, which CI's sample step sets), which leave some
  actions without a move; the step check shares the reading of a value as its domain index
  (`value_term` in the encoding, `core/prove/encode/compare_tv.rs::ground` in the check), the twin's build and the
  native step with what it checks. Elsewhere the encoding is tied to the
  native step by reading and differential tests, under `core/prove/` only `Enc::one_of` has a
  Kani harness, and only the miner's sets have a twin (`mined_seen`), not the encoding.
  `proof_equivalence` skips 135 comparisons on the samples. The header of
  `z3_guarded_null_beside_present` says BFS breaks its rule at `--int-range-max 6`, which no
  test runs.
- **B2.** A proof compares with its own system only the builds its printed `--int-range-max`
  range was found by, the two ends among them; between them Lemma U is a reading of the code,
  checked by the reference interpreter on its subset, and the comparator is trusted code
  written from Lemma U's statement. The premise check catches only a premise z3 answers
  `unsat` for; an unsatisfiable one it answers `unknown` for passes. The cvc5 replay covers
  CI's queries, not users' runs, and a printer fault that changes the text's meaning (H2)
  passes it.
- **B6.** Step pruning has no test; that a step changes only `Wr(a)` is checked write by
  write on the native step in every build (A1), and read on the encoding.
- **B7.** No test checks that an unstateable rule is `out of scope`, that a guard is dropped,
  or the `note:` line.
- **B9.** No test plants a false or capped mined lemma.
- **B11.** The sketch covers only its central case, a false `.lemma()` being dropped.
- **B12.** H4 rests on z3 printing each command's output in the order of the commands.
- **B13.** No test compares runs on two machines.
- **B14.** Independence from the solver count is empirical.
- **B16.** "Refuting it changes no other verdict" is argued for one round only: the CTI
  clauses of a rule that falls join the next round for every rule, so with the refuted rule
  tried another rule could be proved that is not without it, and no argument or test rules
  that out. The checks z3 gives up on by itself are counted, not asserted. A wrong `proved`
  that is wrong only past one instance per entity, or at one instance where the enumeration of
  K's states did not finish under its cap, turns a cone stopped at the memory limit into a
  wrong `ok` (residual risk 2): the checks of the kept set read the states the miner's runs and
  the one-instance step check reached, and every state of K at one instance only where every
  slice finishes with no move escaping; the slices rest on the reads `pred_reads` and
  `action_reads` compute. The checks share the built system with the run, the native one
  `eval`, the other two `eval_in`, the encoding's text and the native step.
- **B18.** No test asserts that `proved` covers state rules only.

**The native verifier**

- **N2.** The table harnesses cover the shared table only, up to 4 indices (9 in one table
  of two groups); hashbrown's table, which release builds keep, has no harness. A release
  build does not check a look-up (`check_rows` cost 0.6% to 0.9% of a default `verify`): a
  look-up that misses a row the table holds stores the state twice, which costs work and a
  wrong state count, not a skipped state.
- **N4.** The loom model and the test jitter of native-bfs-parallel.md are not
  built, and no workflow runs Miri.
- **N5.** No test checks an `always` trace that `ComponentRun::decide_property` found against an
  expected one (`core/tests/lasso.rs` checks `explain_property`'s on hand-built lassos). Past the closure check's
  cap, or on a run the check does not read (N1), the admission check's skip of a rule rests on its proof and the `rule_skip` twin alone.
- **N8.** TLC cannot state `can_reach`. The naive oracle shares the step relation and the
  evaluator, and does not cover entity cones up to symmetry. That the reported state is the
  first in BFS order rests on the proof alone.
- **N9.** The Lean proof states the acceptance criterion, not `avoid`'s code, and the
  run-time certificate's argument is on paper; what the certificate shares with the search
  (the run's graph, the predicates, `fair_steps`, `expanded`, a reduced run's looping flags) and the choice of binding and
  start are read from the code.
- **N10.** No Lean theorem covers a stopped graph: the value of `expanded` is read from the
  code.
- **N11.** The lasso checks share code with the search they certify (the step relation and
  `Property::fair_instance`; `holds_bound` and `triggers`), so a fault there passes both.
  Only the lasso's steps are held to the semantic reference, which evaluates no temporal
  formula and no fairness, and only on its subset and an unreduced system.
- **N13.** The second half of `a_path_that_does_not_replay_is_a_fault` never runs.
- **N14.** No test asserts by name that a value whose only way out is a delete is no deadlock;
  one corpus case has such a value and expects `ok`. TLC's deadlock is another reading (T6).
- **N16.** No test drives `trace_violations` with a stored path that fails to replay through
  the run's own step relation (the plants of I1 drive it only with one the reference does not
  take). The
  internal invariants of [Panics left on a lift's way](./claims.md#panics-left-on-a-lifts-way)
  are unchecked, but for two: a lift and a class table hold `Extended::rebuild` to a digest
  of the build the reduction made, and every restriction asserts that it keeps `now` with a
  `Tick`.
- **N17.** As N4: the output's independence from `RDRA_JOBS` has the same open items. No test
  makes the symbolic engine give up in a crowded pool, so the rerun alone that keeps its
  give-up independent of `RDRA_JOBS` is read from the code.
- **N19.** `refines` checks variable projections only, onto a model with no `drives`
  proposition, split use case or event, and with no read of `now` in either model. `can_reach` goals and a liveness verdict that
  needs its `.fair` do not transfer, and the variant is a sum of counts of rows. The transfer
  holds at the bounds both searches ran at, but for a state rule z3 proves when the invariant
  establishes the refinement with z3, and that at the run's Int range only, where Lemma U is
  not checked for the two builds; liveness transfers at the bounds only, and the binding of
  `H`'s params to `L`'s makes R6 incomplete beyond a weak invariant's incompleteness. `verify`
  leaves to the refinement only the forms `same_checks` compares, reads no vacuity of a check
  it leaves, and still runs the proof on it; that the system `verify` builds of `L` is the one
  the mapping reads rests on comparing their variables and entities. The trace `refines`
  prints to a failure is not replayed through the step relation before it prints. The Lean
  comparison covers pairs in the semantic reference's subset of at most 400 states of `L`, but not
  one whose `H` has a property that compares two entities' columns; that the dumped
  `Model.props` is the property the model states rests on the translation and `deep-check`,
  and the projection on built states is held to the one on deep states through the decoding
  `deep-check` compares, not by a proof.
- **N20.** The overlay theorem is over abstract action systems and reads no Rust code, and the
  verdict of `refines` does not rest on it: the checker compares every step of the elaborated
  model with the steps of the app model, so a failure is found at any step. The elaboration
  does not guarantee the role conditions (decision D4 of
  [layered-lifecycles.md](../design/layered-lifecycles.md#decisions) is a syntactic check over
  nine predicate names, and
  a use case the app model never takes a step of is a stutter); the theorem explains why only
  commit steps can fail.
- **N21.** The certificate does not check that a step's moves depend only on its group's read
  cells: the two-fill check catches a step that reads a cell outside them only where the two
  fills tell that cell's values apart, and that `step_cells` computes the cells the Lean
  theorem assumes is read from the code. Nor does it check the Lean theorems' hypothesis
  `hfill`, that every state of the set holds the fills' value on a cell where the two fills
  agree: that is read from the code too (the second fill is the first plus one modulo the
  cell's domain, and the learner admits no value outside it). That saturation builds the least set, on which the
  exact count rests, is not checked at run time. A cone past 4,294,967,295 states has no twin;
  tests hold such counts to their closed forms (`cli/tests/verify_cli.rs::the_symbolic_engine_decides_a_cone_past_the_states_bfs_numbers`, `::the_symbolic_engine_decides_a_shared_cone_past_the_states_bfs_numbers` (main only), `::the_symbolic_engine_decides_a_standalone_safety_cone_past_the_states_bfs_numbers` (main only), `::tlc_leaves_a_cone_past_the_states_bfs_numbers_to_the_native_checker` (main only)). That the code's split of a binding into the ways
  its guard holds computes `proofs/lean/RdraIsh/SymLift.lean`'s groups is read from the code,
  and held to the unsplit groups by the `symbolic_groups` twin.
- **N22.** The readers on the set have no paper or Lean proof; the `shadow` twins and the
  engine-off comparison are their evidence, and past 4,294,967,295 states they have no twin
  but `symbolic_invariants` and `symbolic_vacuity`, which read a rule's whole projection only
  within 2^20 rows.
  One test holds a cone the engine decides where explicit BFS stops at the memory limit; none
  makes a later cone finish with the engine on where it stops with it off.
  Under `--with-tlc` a safety cone the engine decides past 4,294,967,295 states gets no TLC
  run (T2), so past that
  count nothing but the certificate and the readers stands behind the engine's verdict.
- **N23.** The readers' projection diagrams and the memos of a projection, the certificate's
  memos, the refinement's memos other than the loop marks' and its tries, the walks that read
  the class moves, and the tables `of_symbolic` builds are not charged to `--memory`.

**Agreement with TLC**

- **T1.** The printed reduced step has no per-construct argument. The run-time state count
  covers the state-model modules TLC counts only, and equal counts do not show equal graphs. No
  sample and no `bfs_and_tlc_*` fixture has an addition `sets(UC, E.c == E.c + k)`, so no graph
  comparison sees its printed form; TLC meets it through the verdicts of one corpus case.
- **T2.** The traces of a property cone's earlier TLC runs (the cone's once `_Full` ran, either
  once `_WF` ran), of a safety cone's several-worker run that a one-worker run replaces, and
  of a state model's run are not replayed.
- **T5.** The 26 `VERIFY_FALLBACK` cones meet TLC at 1 instance only in the sample
  comparison. For the 13 of oidc-auth, `verify --with-tlc` in CI runs at 1 instance only too,
  so oidc-auth's browser
  flow at 2 instances rests on the native checker alone; of the other 13, by the code, it
  runs TLC at 2 instances on the 5 invariant and `after` cones only, and whether an entity cone of those
  roots shares its variables with an invariant's cone, and so meets TLC there, is open.
- **T6.** TLC's deadlock check is one-sided.
- **T7.** Each corpus header checks only the model it names.
- **T8.** A wrong safety `ok` is not checked at run time when its run is up to symmetry or past
  the closure check's 2^20 states or 2^24 moves, when its cone is covered by another, or when
  its havoc systems or a proof decided it, nor is the `ok` of a check decided again on its refined or exact cone
  (`recheck_on`), of the bound escalation, or of an `always`, `stable`, `unchanged` or `precedes` property (the closure check reads no run made for one and never evaluates a property's predicate); where the closure check runs, it shares the built system, `eval` and,
  on a reduced cone, the reduced step with the run. A safety `ok` of a cone
  the symbolic engine decides is held to the set's certificate, which does not check that a
  step reads only its group's cells (N21). A `proved` is checked
  at run time against the states the explorer reached and, at one instance per entity, against
  every state of its kept set where that enumeration finishes, not past one instance (B16).
- **T9.** The random-model comparison is no required check (Process, below).
- **T11.** Batch JVMs are never compared with processes on a cone past 5,000 states or on a
  whole-model run, and the comparison is in no required check.
- **T13.** No Kani harness covers the canonical form, the TLA+ printer or the comparison.
- **T14.** A call above a shadow twin's cap is not compared, nor is a call of a twin whose run
  stopped, and a twin checks two implementations, not a specification.
- **T15.** No TLC-side mutation run has completed, so it has no kill rate; the mutation runs
  start only by hand and are no required check.

**The syntax**

- **S1.** Rests on logos, which the project does not verify; it is compared with a reference
  lexer on generated strings and the samples, not proved. Where a lexer error ends is logos's own.
- **S2.** The proof is relative to stated contracts of chumsky 0.9 and its `stacker` feature; the
  stack one parser level takes, and the stack a walk at the limit takes, are measured, not
  derived.
- **S4.** The generators draw from finite pools; `fmt` can move a comment inside a multi-line item
  ahead of one that trails the item's first line. On two inputs no generator draws the printed
  text parses to another AST: `input` or `derived` on a kind other than `field`, which `fmt`
  writes as `source` and that kind reads as a requirement's source, and a slot of one value
  written twice, where the `bare_values` entry of an overwritten value without quotes is lost.
- **S5.** The inputs are finite and mutated by one token; the test's PEG reading of the grammar
  block is its own and is not verified, and it cannot see a side condition the parser leaves
  out: those of `offset` and of an empty `in ()` are held by unit tests instead, and neither
  test has an input for `@derived(...)` or for a chain call of a property other than
  `.global(...)`.
- **S6.** No legacy form is deprecated at this commit, so the path that rewrites with a warning
  instead of an error has no live case.

**The front end**

- **F1.** Single-file models only, without a clock, systems up to 600 states at two rows per entity; moving a
  statement is not covered, as it can rename a rule or reorder a split use case's groups.
- **F2.** No argument; the inputs are finite. One model breaks the build half: a property that reads a column of a published entity panics in the build (F4's gap; the fix is open as #839).
- **F3.** One probe per name and context; a reference replaced by another declared name, which
  resolves wrongly, is not probed, nor is a name of the refined model in a
  `refines(..).maps(low, high)`, which `rdra-ish refines` resolves. The claim does not hold
  for a name in an argument of a chain call the analysis reads for its presence alone, among
  them `.lemma(...)`, `.apart(...)` and `.optional(...)`: an undeclared name there draws no
  diagnostic, and no corpus case or sample has one.
- **F4.** Only reads through `read_slot` are checked. A column a `relate(..).key(..)` adopts has
  no variable, and `read_slot` does not record its read: a rule or condition that compares it
  reads a constant, with no error (reproduced; the fix is open as #837).
  A property that reads a column of a published entity stops the build with a panic, a tool
  error, not the `UnsupportedComparison` D2 states (reproduced; the fix is open as #839).
- **F5.** The Lean theorem assumes the expansion's shape, which the analysis enforces with
  errors that only tests check. The Lean model has no link writes; that a link write of the
  expanded entity on another key leaves the `@per` key alone is read from the code.
- **F6.** Only actors are renamed onto entities in the corpus; other pairs of kinds that share
  a name are covered by unit tests alone, and no Lean proof covers name resolution.

**Process**

- None of the CI checks is required: main has no branch protection and the repository no
  ruleset (`gh api`), so merging on green checks is a convention (T9, T11, T15;
  [tlc-agreement.md, "Process gates"](./tlc-agreement.md#5-process-gates)).
- The proposal to restate items 2 and 3 of the release gate to match what runs, and to keep
  item 7 as the owner's judgement,
  ([native-temporal-verification.md, "Migration", "The release gate"](../design/native-temporal-verification.md#migration))
  awaits the owner's decision.

## Documents

| Document | Contents |
|---|---|
| [Semantics and notation](./semantics.md) | The transition system `T_β(M)` a model denotes, defined from the model's text, the meaning of every rule and property on it, fairness, scopes, and the verdict vocabulary. Definitions D1 to D25. |
| [Claims inventory](./claims.md) | One row per guarantee the tools make or the docs claim, with its evidence classes, code, tests, and open gap: I1 to I3 (the build), A1 to A31, B1 to B18, N1 to N23, T1 to T16, S1 to S6, F1 to F6, and the summary by evidence class. |
| [(a) Cones of influence and reductions](./cones.md) | The cone of a check and its closure; when a cone's reachable set is the projection of the model's and when it is a superset; the reduction by an independent sub-lifecycle and its quotient; `_WF` runs on reduced cones; instance symmetry (the group, orbits, entity cones, the keys of a deleted row); the havoc split of a safety cone; bound escalation to N+1 and N+2 instances; memory caps and the meaning of `not decided`; the partition read off the symbolic engine's set; the value-classes retry of an undecided safety cone. Claims A1 to A31. |
| [(b) Theorem proving with z3](./z3.md) | The SMT encoding (`core/prove/smt.rs`, `core/prove/encode.rs`), what is folded and how Int terms are bounded; induction with Houdini; the lemma candidate shapes; what `proved` covers for any number of rows and what `.lemma()` adds to the trust base; rlimit determinism; the certificate cache; how proof and BFS refutation interact. Claims B1 to B18. |
| [(c) The native verifier](./native.md) | BFS and the packed state store; parallel exploration and why it computes the one-thread result; safety, liveness under fairness, the temporal operators, `can_reach`; lifting a counterexample from a reduced or symmetric run to the model; cones decided from the symbolic engine's set, its certificate, readers and memory. Claims N1 to N18 and N21 to N23 (N19 and N20 are in [refinement.md](./refinement.md)). |
| [(d) Agreement with TLC](./tlc-agreement.md) | The TLA+ translation, the agreement rules, the engine corpus, the sample and random-model comparisons, shadow twins, Kani harnesses, the mutation run, and known disagreements. Claims T1 to T16. |
| [(e) The syntax](./syntax.md) | The tokens, the grammar as a parsing expression grammar, the side conditions the parser checks, and what the lexer, the parser and the printer guarantee: tiling, termination, fail-closed errors, the printer as a right inverse of the parser, the written grammar, legacy forms. Claims S1 to S6. |
| [(f) The front end](./frontend.md) | The resolver and `build_model`: the built system does not depend on layout or spelling, the front end returns on every input, an unknown reference is reported, a column a rule reads has a variable, `@per` builds its explicit expansion, and a bare name resolves by the kind of its slot. Claims F1 to F6. |
| [(g) The local check](./local-check.md) | Paper proofs (P-full) that the local check holds a built system to its model's transition system at the bound the check accepts, fragment by fragment: [`Core₀`](./local-check.md), [`Core₁`](./local-check-keys.md) (keys), [`Core₂ₐ`](./local-check-reads.md) (reads of other rows), [`Core₃ₐ`](./local-check-two-rows.md) (two-row steps), [`Coreₛ`](./local-check-splits.md) (split use cases). The Lean proofs in `proofs/lean/RdraIsh/Deep/` follow them lemma by lemma. Evidence for claim I1 on those fragments. |
| [(h) Refinement between two models](./refinement.md) | Paper proofs (P-full), checked in Lean, that a protocol-level model refining a use-case-level model under a state map and a label map with stutters inherits its state rules, `after` assertions and traces, that refinements compose, that the step condition on an inductive invariant suffices, and that leads-to properties transfer under a variant that falls on the stutters; the per-action conditions for a projection of variables; why `can_reach` and per-instance fairness do not transfer; the overlay instance; and what `rdra-ish refines` and `verify` implement of it. Claims N19 and N20. |

Each theme document takes its rows of the [claims inventory](./claims.md) as its table of
contents: it states each of its claims as a proposition in the notation of
[semantics.md](./semantics.md), gives the proof or proof sketch or names the check that
stands for one, and states the assumptions; (a) to (e) also list threats to validity and
related work, and (f) its threats to validity.

### Reading order

1. [semantics.md](./semantics.md), whole. Everything else is stated in its notation.
2. [claims.md](./claims.md), to see what is claimed and how well each claim is supported.
3. (c), then (a). The native verifier decides a check on one explored graph; the cone
   document says why a graph of a cone, a reduced cone, or a quotient by symmetry decides
   what the model's graph would.
4. (b), which is independent of (a) and (c) except for the interaction with BFS
   refutation and bound escalation.
5. (d), since it is the evidence for claims the others make.
6. The other rows of the table above, each of which stands on its own.

### Relation to the existing notes

<!-- derived-from ../formal-verification.md -->
<!-- derived-from ../engine-agreement.md -->
<!-- derived-from ../state-derivation.md -->

The notes below are written for modelers and contributors, and record the design decisions
and measurements behind each feature. This directory does not replace them. Where a theme
document and a note disagree, the theme document states the code's behavior; the note is
corrected in its own pull request.

| Note | Audience and role | Theme |
|---|---|---|
| [formal-verification.md](../formal-verification.md) | Modelers: what `check`, `verify`, `--with-tlc`, and `--prove` print and decide. | all |
| [engine-agreement.md](../engine-agreement.md) | Contributors: the agreement rules and the tests that hold the engines to them. | (d) |
| [state-derivation.md](../state-derivation.md) | Modelers and contributors: the transition system, bounds, cones, and findings. | semantics, (a) |
| [design/cone-soundness.md](../design/cone-soundness.md) | The soundness arguments for cones, the sub-lifecycle reduction, and `_WF` on a reduced cone. | (a) |
| [design/instance-symmetry.md](../design/instance-symmetry.md) | Design and measurements of the quotient by slot permutations. | (a), (c) |
| [design/native-temporal-verification.md](../design/native-temporal-verification.md) | Design of the native temporal checker and its migration from TLC. | (c), (d) |
| [design/native-bfs-parallel.md](../design/native-bfs-parallel.md) | Design and measurements of parallel BFS and its shared table. | (c) |
| [design/counted-events.md](../design/counted-events.md) | Counted triggers: semantics, cones, TLA+, z3. | semantics, (a), (b) |
| [design/counting-rules.md](../design/counting-rules.md) | Counted quantifiers and per-entity instance counts. | semantics, (a), (b) |
| [design/event-order.md](../design/event-order.md) | Raised marks, and the rounds of the reduction (monotone inputs, the size guard, the node fold). | semantics, (a) |
| [design/tlc-scheduling.md](../design/tlc-scheduling.md) | How TLC runs are scheduled under `verify --with-tlc`. | (d) |
