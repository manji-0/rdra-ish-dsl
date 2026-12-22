# The theory of rdra-ish's verification

This directory states what rdra-ish's verification tools decide, under which assumptions,
and on what evidence, for a reader trained in formal methods. Each document defines its
terms before it uses them, states its guarantees as propositions, and says for each one
whether it rests on a proof, a mechanical check, a differential test, a targeted test, a
run-time check, or an assumption.

This document describes main at `fe4f154c`.

It is the entry point: what the guarantees rest on; the residual risks; the known
limitations; and a map of the documents. The guarantees, with their evidence and tests, are
the rows of the [claims inventory](./claims.md). Code is cited by path and symbol, with the
abbreviations of the [claims inventory](./claims.md#how-to-read-a-row): `core/` is
`crates/rdra-ish-core/src/lifecycle/`, `cli/` is `crates/rdra-ish-cli/`, and `emit/` is
`crates/rdra-ish-emit/src/`. Any other path (`proofs/`, `scripts/`, `.github/`) is from the
repository root.

## What the verifier guarantees

A model `M` at bounds `β` denotes a transition system `T_β(M)`, defined from the model's
text in [semantics.md](./semantics.md) (D1 to D13; D24 under a scope). Every engine reads the one system the build
returns, so every guarantee is about that system, and is about `T_β(M)` exactly when
the build implements the definition (claim [I1](./claims.md#0-the-build)). The verdicts
are those of [semantics.md, D23](./semantics.md#d23). The guarantees are the rows of the
[claims inventory](./claims.md); the [Documents](#documents) table maps the themes to their documents.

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
  the per-construct argument for the TLA+ printer (T1), and every row whose Classes cell lists `P-sketch`
  in the [claims inventory](./claims.md) (27 rows, counted in its
  [summary by evidence class](./claims.md#summary-by-evidence-class)).
- **Lean** (4.36.0, its kernel and the three standard axioms) for the Lean proofs that the
  evidence of A8, A9, A10, A11, A12, A15, A18, A20, A21, A23, A29, A31, N9, N19, N20, N21 and F5 cites, and for the deep embedding that I1's comparison reads ([proofs/lean](../../proofs/lean/README.md)).
- **Kani** and the Rust compiler. Every build, release included, compiles with overflow
  checks (the `release` profile of the workspace `Cargo.toml`), so a fixed-width integer that
  wraps panics instead.

## What every run checks

<a id="run-time-checks"></a>

Every run, in every build, makes the checks that the rows of the
[claims inventory](./claims.md) give as class **R** evidence
([How to read a row](./claims.md#how-to-read-a-row)); a row's Evidence cell, or the theme
document section it links, states each.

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
   most 2^16 initial states), finishes under its cap, and finds no move that escapes the encoding and no candidate it leaves open (`Inductive::closed`). Past one instance it does not show K inductive: a `proved` that is wrong only at more
   rows than one instance, or at one instance where the enumeration did not run or finish, met an escape or left a candidate open, still rests on z3's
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
   edge, whose image of the edge's successor a build without the `shadow` feature checks only on a
   counterexample (a `shadow` build checks every edge when the plain run completes within
   200,000 states, `Twin::OrbitLiveness`), and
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

There is one bullet per row of the [claims inventory](./claims.md) whose Open gap is not
empty, led by that row's ID; the row's Open gap cell states the gap. A test in
`cli/tests/export_gate.rs` fails when a row with a gap has no bullet here, or a bullet names a
row without one. The bullet under "Process" leads with no row ID: it is about the repository,
not a claim. The list is what has been found, not a bound on what exists.

**The build and the language**

- **I1.** [claims.md, (0)](./claims.md#0-the-build)
- **I2.** [claims.md, (0)](./claims.md#0-the-build)
- **I3.** [claims.md, (0)](./claims.md#0-the-build)

**Cones, the reduction, and symmetry**

- **A1.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A2.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A5.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A6.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A8.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A10.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A11.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A13.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A14.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A15.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A16.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A18.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A20.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A21.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A23.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A24.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A26.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A28.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A29.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A30.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)
- **A31.** [claims.md, (a)](./claims.md#a-cones-of-influence-and-reductions)

**Proofs with z3**

- **B1.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B2.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B6.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B7.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B9.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B11.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B12.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B13.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B14.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B16.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)
- **B18.** [claims.md, (b)](./claims.md#b-theorem-proving-with-z3)

**The native verifier**

- **N2.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N4.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N5.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N8.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N9.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N10.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N11.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N13.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N14.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N16.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N17.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N19.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N20.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N21.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N22.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N23.** [claims.md, (c)](./claims.md#c-the-native-verifier)
- **N24.** [claims.md, (c)](./claims.md#c-the-native-verifier)

**Agreement with TLC**

- **T1.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T2.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T5.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T6.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T7.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T8.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T9.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T11.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T13.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T14.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)
- **T15.** [claims.md, (d)](./claims.md#d-agreement-with-tlc)

**The syntax**

- **S1.** [claims.md, (e)](./claims.md#e-the-syntax)
- **S2.** [claims.md, (e)](./claims.md#e-the-syntax)
- **S4.** [claims.md, (e)](./claims.md#e-the-syntax)
- **S5.** [claims.md, (e)](./claims.md#e-the-syntax)
- **S6.** [claims.md, (e)](./claims.md#e-the-syntax)

**The front end**

- **F1.** [claims.md, (f)](./claims.md#f-the-front-end)
- **F2.** [claims.md, (f)](./claims.md#f-the-front-end)
- **F3.** [claims.md, (f)](./claims.md#f-the-front-end)
- **F4.** [claims.md, (f)](./claims.md#f-the-front-end)
- **F5.** [claims.md, (f)](./claims.md#f-the-front-end)
- **F6.** [claims.md, (f)](./claims.md#f-the-front-end)

**Process**

- None of the CI checks is required: main has no branch protection and the repository no
  ruleset (`gh api`), so merging on green checks is a convention (T9, T11, T15;
  [tlc-agreement.md, "Process gates"](./tlc-agreement.md#5-process-gates)).

## Documents

| Document | Contents |
|---|---|
| [Semantics and notation](./semantics.md) | The transition system `T_β(M)` a model denotes, defined from the model's text, the meaning of every rule and property on it, fairness, scopes, and the verdict vocabulary. Definitions D1 to D25. |
| [Claims inventory](./claims.md) | One row per guarantee the tools make or the docs claim, with its evidence classes, code, tests, and open gap: I1 to I3 (the build), A1 to A31, B1 to B18, N1 to N24, T1 to T16, S1 to S6, F1 to F6, and the summary by evidence class. |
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
stands for one, and states the assumptions.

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
