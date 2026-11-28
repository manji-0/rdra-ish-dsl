# Phase 4 extensions and the external-models item (roadmap T9, T15, T17, T18)

The issue marks T15–T18 optional. This page records what was done for each and what remains. It
describes main at `9e4a123`.

## T15: certificates for `proved` and for `ok`

**Residual risk 2** of [docs/theory/README.md](../theory/README.md#conclusion): an `ok` and a
`proved` are not checked at run time.

### `proved`: every z3 answer re-checked by a second solver (done, offline)

A `proved` rests on `unsat` answers of z3: initiation and consecution of the inductive set Houdini
keeps (z3.md, Theorem 1, under H1: z3 answers `unsat` only for unsatisfiable queries). The example
`crates/rdra-ish-core/examples/prove_transcript.rs` records every SMT-LIB command z3 receives in one
prover run. [scripts/paper/smt-crosscheck.py](../../scripts/paper/smt-crosscheck.py) replays that
transcript through z3 and through cvc5. For cvc5 it removes z3's own options (`:rlimit`, `:smt.mbqi`)
and sets the logic after each `(reset)`. It then compares the `check-sat` answers in order. The
transcript is the certificate. It is self-contained SMT-LIB, so any SMT solver can check it,
without rdra-ish.

| Root | Queries | unsat (z3) and unsat (cvc5) | unknown, both | sat (z3), unknown (cvc5) | unsat (z3), sat (cvc5) | Rules proved |
|---|--:|--:|--:|--:|--:|--:|
| patent-ops | 1,116 | 1,111 | 4 | 1 | 0 | 13 |
| clinic-ops | 4,083 | 3,994 | 88 | 1 | 0 | 13 |
| food-permit-ops | 3,842 | 3,783 | 58 | 1 | 0 | 14 |
| insurance-claim-ops | 3,372 | 3,313 | 58 | 1 | 0 | 23 |
| oidc-auth | 13.8 MB transcript; the replay did not finish in 590 s | | | | | 16 |

Data: [eval/data/smt-crosscheck.txt](./eval/data/smt-crosscheck.txt). z3 5.4.1 and cvc5 1.4.2 from
nixpkgs.

- On four domain models, cvc5 answers `unsat` to every one of the 12,201 queries that z3 answered
  `unsat`. So the 63 `proved` rules of these models no longer rest on z3 alone: H1 is needed for one
  of two independent solvers, not for z3 in particular.
- The cross-check covers H1 only. It does not cover H2, that the SMT text means the encoding of the
  system: both solvers read the same text. It also does not cover B1, the faithfulness of the
  encoding.
- It runs offline, as a script. Making it a run-time option (`--prove --cross-check cvc5`) would put
  the second solver on every `proved`. A smaller certificate would hold only the final round:
  `Decl`, `Init`, every `Step_a`, and the kept set `K`, with one initiation and one consecution query
  per member of `K`. Its size is about one Houdini round instead of the whole search.

### BFS `ok`: a reachable-set certificate (built for unreduced cones)

The certificate is the set `R` of states a complete run stored.
`crates/rdra-ish-core/src/lifecycle/certificate.rs` writes it (`ReachCertificate::write`: a magic
line, the width, the count, then the raw states), reads it back, and checks three facts with the
step relation alone (`TransitionSystem::check_reach_certificate`): every initial state is in `R`;
every successor of every state of `R` is in `R`; every invariant holds in every state of `R`. Then
`Reach ⊆ R`, so the invariants hold. The checker uses none of the search's code: no frontier, no
parents, no packed store, no table, no threads. It refuses a reduced cone (`CertFault::Reduced`),
whose class moves are not a cone's steps, and a run that stopped (`CertFault::Incomplete`).

`crates/rdra-ish-core/examples/paper_certify.rs` certifies every distinct safety cone of a sample,
unreduced. It writes each certificate to a file, reads it back, checks it, and then plants two
faults in the largest certificate, which the check must reject. Data:
[eval/data/certificates.tsv](./eval/data/certificates.tsv).

| Run | Cones certified | `ok` | Largest certificate | Its check |
|---|--:|--:|---|--:|
| five domain models, 1 instance | 51 | 51 | 30,277 states, 113,434 moves, 1.5 MB (oidc-auth) | 57 ms (run: 23 ms) |
| patent-ops, 2 instances | 11 | 10 | 1,494,339 states, 9,285,628 moves, 66 MB | 3.8 s (run: 1.6 s) |
| `formal-verification-fail/order.rdra`, 2 instances | 1 | 0 | 7 states | rejected: `Violated { invariant: "Inv_Order_0" }`, as the sample expects |

- Every certificate of a cone whose rules hold checks `ok`. The certificate of the failing sample is
  rejected for the invariant that `verify` reports violated.
- patent-ops' `Forbidden_OfficeAction_3` cone has more than 20 million states unreduced, so its run
  stops at the example's cap and it gets no certificate. `verify` decides that cone reduced
  (1,341,707 states). A certificate of a reduced cone would be the reduced run's states plus the
  split and partition certificates that every build already checks, read by a checker of the class
  moves. That checker is not built.
- **Planted faults.** On every sample run, dropping one state from the largest certificate fails
  with `SuccessorMissing` (patent-ops at 2 instances: a successor of state 1,494,178 by
  `DecideFiling`). Adding a state with one changed byte fails too, since its successors are not
  certified.
- **Cost.** The check takes 2 to 3 times the run of the same cone. Raw certificates are 66 MB for
  1.5 million states. Packing them as the store does (46 bytes to 76 bits per state on patent-ops) would make them
  about 5 times smaller.
- **Limits.** The checker computes successors with the same step relation as the run, so it does
  not catch a fault in the builder (residual risk 1). It catches faults in the search, the store,
  the parallel exploration and the caps. It covers state rules, not `after` assertions or
  properties. It is an example, not a flag of `verify`: wiring it in as `verify --certify DIR` is
  the remaining step.

## T17: the requirements-to-code chain

`check --code` generates again every file named in a project's `[code]` tables and compares it with
what is on disk (`fresh`). It then runs the compiler on a probe (`build`), and runs a conformance
test that replays the model's traces against the service (`run`) ([cli-reference.md, `check
--code`](../cli-reference.md#check---code)). codegen is experimental, so the claim is scoped to
what the tests show.

**Case study.** The repository's tests carry a complete chain on one model
(`crates/rdra-ish-cli/tests/fixtures/codegen/conformance.rdra`, an order with payment, shipment and
cancellation). `codegen --code` generates the Rust domain code and the trace file. A reference
service crate implements the use cases. Each test then plants one kind of drift between the model
and the code, and `check --code` must report it as a named diagnostic. We ran both test binaries
with `RDRA_REQUIRE_CODEGEN_TOOLS=1`, so that a missing toolchain fails instead of skipping: 26 of 26
pass (`cargo test -p rdra-ish-cli --test codegen_code_build --test codegen_code_check`, 57 s including
the build).

| Level | Planted drift | Reported as |
|---|---|---|
| `fresh` | the generated domain file edited by hand | edited file, by its text |
| `fresh` | the trace file edited | edited traces, by their hash |
| `fresh` | the model changed after generation | model changed |
| `fresh` | other generator options in `rdra.toml` | generator changed |
| `fresh` | a generated file deleted | missing file, with what writes it |
| `build` | use case `Ship` not implemented | `CodeMissingUseCase_Ship`, mapped from rustc E0277 to the model line of `usecase Ship` |
| `build` | `Ship`'s implementation empty | `CodeMissingUseCase_Ship` (E0046) |
| `build` | `commit_cancel` missing | `CodeIncomplete_Cancel` (E0046) |
| `build` | `Pay` takes a bare integer for `OrderId` | `CodeSignature_Pay` (E0053) |
| `run` | the service skips the core of `Pay` | `CodeConformance`: the store differs from the model after `Pay` |
| `run` | the service drops a row | `CodeConformance`: a `Shipment` row the model has and the service lacks |
| `run` | the service accepts `Cancel` where the model's guard refuses it | `CodeConformance`: the model refuses `Cancel 101` here, and the service ran it |
| `run` | the service's preparation step writes unconditionally | `CodeConformance`: prepared before `Place` changed a row it writes |
| `run` | the service ignores the trace's ids | the self-check of the conformance run fails |

**Scope of the claim.** Every planted drift of these kinds is detected on this one model. The
conformance level replays traces generated from the model's own state space up to a cap
(`conformance_states`), so it covers behaviours the traces reach, not all behaviours. A capped suite
warns, and `--deny-incomplete` fails it. codegen and `check --code` are experimental. The case study
ran first on Rust. The same planted omissions and faults for TypeScript
(`codegen_code_build_ts`, 7 tests) and Go (`codegen_code_check_go`, 10 tests, including a probe
compiled for every sample) also pass: 17 of 17 with `tsc` and `go` required, 175 s. Paper 1 and Paper 2 make no claim about
the code chain. A paper on it would need models and services from outside the project (T9).

## T18: agent feedback study (protocol, two-round pilot, study on the RFC text)

Kept separate from the papers, as the issue asks.

**Protocol** for a later short paper:

- **Question.** Do coding agents write correct lifecycle models more often when they see the
  verifier's output (shortest counterexamples, `not decided` notes) than when they see only static
  diagnostics?
- **Arms.** (A) the agent may run `rdra-ish lint` and `fmt` only; (B) it may also run `check` and
  `verify`, and read their counterexamples.
- **Scoring.** The task fixes the identifiers, so hidden acceptance rules can be appended to the
  agent's model and decided by `verify`. Also scored: the agent's own rules, use cases that never
  run, and tool runs.

**Pilot, round 1** ([eval/t18-pilot/](./eval/t18-pilot/)). One task, a bike rental desk with five business
rules ([spec.md](./eval/t18-pilot/spec.md)), not modelled anywhere in the repository. Hidden checks
([hidden.rdra](./eval/t18-pilot/hidden.rdra)): three cross-entity state rules, a `stable` property
for "only a reserved rental can be cancelled", and the fair `leads_to`. A reference model
([reference.rdra](./eval/t18-pilot/reference.rdra)) passes them. The task's trap is two
reservations of one bike, which only a run at 2 instances exercises. Four agents ran it (the same
model as this session), two per arm, each from the same prompt except the arm's rules.

| Run | Arm | Tool runs | Own model, `verify` | Hidden checks | Rule statements |
|---|---|---|---|---|--:|
| A1 | lint only | 3 (`lint` 1, `fmt` 2) | ok | all pass | 7 |
| A2 | lint only | 4 (`lint` 3, `fmt` 1) | ok | all pass | 8 |
| B1 | verify | 6 (`check` 1, `lint` 2, `verify` 1, `fmt` 2) | ok | all pass | 6 |
| B2 | verify | 12 (`check` 1, `lint` 2, `verify` 3, `fmt` 6) | ok | all pass | 6 |

**Reading of round 1.** No difference between the arms: all four models pass every hidden check.
The task is too easy to separate them, a ceiling effect. Each agent guarded `StartRental` by the
bike's state, which defuses the two-reservation trap. The arms differ in what the agents could
*say*: the arm-A agents reported their rules as unverified, and the arm-B agents as verified at 2
instances. All four named rule 4 ("only a reserved rental can be cancelled") as the requirement that
no state rule can state, because it reads the state before a step. This is a limit of the
language's rule forms that the pilot surfaced.

**Round 2, a harder task** ([round2/](./eval/t18-pilot/round2/)). The ACME status rules of RFC 8555
in prose ([round2/spec.md](./eval/t18-pilot/round2/spec.md)), the task on which the project's own
first translation was refuted twice (T9 below). Same arms, two agents each, same instructions. The
hidden checks ([round2/hidden.rdra](./eval/t18-pilot/round2/hidden.rdra)) are the three rules and the
liveness property of the verified ACME model, `verify`'s own deadlock and never-runs findings, and a
`precedes` check of rule 2: only a `valid` authorization becomes `expired`, `deactivated` or
`revoked`. The reference model passes all of them.

| Run | Arm | Tool runs | What `verify` made the agent change | Hidden checks |
|---|---|---|---|---|
| A1 | lint only | 4 (`lint` 3, `fmt` 1) | (not allowed) | all pass |
| A2 | lint only | 3 (`lint` 2, `fmt` 1) | (not allowed) | **fails** `HiddenOnlyValidEnds`: a pending authorization can become `expired` |
| B1 | verify | 7 (`check` 1, `lint` 3, `verify` 2, `fmt` 1) | nothing; it used one `verify` run to confirm that removing its own guard breaks a rule | all pass |
| B2 | verify | 11 (`check` 1, `lint` 3, `verify` 4, `fmt` 3) | nothing; `verify` passed on the first run | all pass |

**Reading of round 2.** Arm A 1 of 2, arm B 2 of 2. The difference cannot be credited to the
verifier. Both arm-B agents changed nothing because of `verify`. A2's deviation contradicts the
spec, not A2's own rules, so `verify` on A2's model would not have reported it. Its source is the
reading of rule 2: A2 let expiry move a pending authorization to `expired`, where the spec says the
server considers it invalid. The agents avoided both traps that refuted the project's first
translation (an authorization added to a ready order, a pending order with no way out), because the
prose spec states them. In the project's own translation, the checker found them in the RFC text,
which does not state them as rules.

**Study on the RFC text** ([study/](./eval/t18-pilot/study/)). The pilot's third lesson asked for a
task whose gaps only a run exposes. The study gives the agents RFC 8555 itself (sections 7.1 and 7.4,
fetched from rfc-editor.org), with the identifiers fixed and no prose hints
([study/spec.md](./eval/t18-pilot/study/spec.md)). Three agents per arm. Scoring is
`scripts/paper/t18-score.py`, with two hidden files. [hidden-core.rdra](./eval/t18-pilot/study/hidden-core.rdra)
holds the three state rules and the liveness property of the verified ACME model, plus `verify`'s own
deadlock and never-runs findings. [hidden-reading.rdra](./eval/t18-pilot/study/hidden-reading.rdra)
holds the `precedes` check that only a `valid` authorization ends as `expired`, `deactivated` or
`revoked`, which is the prose's reading of section 7.1.6. The reference model passes both.

| Run | Arm | Own `verify` | Core checks | Reading check | What `verify` changed |
|---|---|---|---|---|---|
| A1 | lint only | ok | pass | fails | (not allowed) |
| A2 | lint only | ok | pass | fails | (not allowed) |
| A3 | lint only | ok | pass | fails | (not allowed) |
| B1 | verify | ok | pass | fails | nothing |
| B2 | verify | ok | pass | fails | nothing; 5 more runs on edited copies showed each guard is needed |
| B3 | verify | ok | pass | fails | nothing; one run on an edited copy showed the guards are needed |

Data: [score-core.tsv](./eval/t18-pilot/study/score-core.tsv), [score-reading.tsv](./eval/t18-pilot/study/score-reading.tsv),
and the six models.

**Result.**

1. On this task, verifier feedback did not change the outcome. Both arms pass every core check, 3 of
   3 each (Fisher exact p = 1). Every arm-A model also passes its own `verify`, which its author never
   ran. A second batch of six runs was not started. With no failure in either arm, it could not
   separate the arms unless failures appeared, and the models are at the ceiling.
2. All six agents, in both arms, read the diagram of section 7.1.6 as letting a *pending*
   authorization be deactivated, expire or be revoked. The RFC's prose names only *valid*. The
   project's own translation first made the same reading, and corrected it only by checking the
   prose. A checker cannot settle this: both readings give consistent models. It is a property of
   the source, and the study found it six times out of six.
3. The verifier arm used `verify` to confirm, and in two of three runs to test their own guards, by
   removing a guard in a copy and watching a rule fail. That is a use of the tool that static checks
   cannot offer, and it did not change the final models.

**What follows for Paper 2 and for the tool.** On well-specified lifecycle tasks, current agents
write models that the verifier finds nothing wrong with, with or without its feedback. Their errors
are in reading the requirements, which a checker sees only as far as the requirements are stated as
rules. The study gives no evidence that verifier feedback improves agent-written models, and no
evidence against it on harder tasks. A follow-up would need tasks whose first plausible model is
inconsistent, not just ambiguous.

## T9: models not written by the authors

All nine sample models and the 91 corpus cases were written by the project's authors. The five
domain models cite public sources for their business rules (statutes, official guidance, the
OpenID specifications), but the modelling choices are the authors'.

**A model of someone else's requirements: ACME (RFC 8555).**
[eval/models/acme-rfc8555.rdra](./eval/models/acme-rfc8555.rdra) translates the status changes of
RFC 8555 (IETF, 2019), section 7.1.6, with the order flow of section 7.4. These are the protocol
behind Let's Encrypt. The requirements (states, transitions, the conditions on them) are the IETF
authors'. Each line of the model cites the RFC text it encodes, and the model's header lists the
simplifications: one order per authorization, no accounts, expiry as a use case.

The checker refuted the first translation twice:

1. `Quantifier_Order_1`, "a ready order has no pending authorization", was violated. The translation
   let an authorization be added to an order that was already ready. RFC 8555 section 7.4 creates the
   authorizations with the order, and the fix is a guard: only a pending order gets an authorization.
2. `Deadlock_Order_status_pending`: an order whose authorizations never resolve stays pending
   forever. RFC 8555 section 7.1.3 gives orders an `expires` time after which the server considers
   them invalid. The translation had left it out, and the fix is the use case `ExpireOrder`.

A check of the translation against the RFC's text then corrected one more point, and the checker
caught the consequence. The prose of section 7.1.6 lets only a *valid* authorization expire or be
deactivated; the first translation had followed an ambiguous connector of the diagram and allowed it
from *pending* too. With the prose followed, `verify` reported
`Deadlock_Authorization_status_pending`: an authorization whose challenge the client never answers
stays pending forever. Section 7.1.4 resolves it. An authorization's `expires` is "the timestamp after
which the server will consider this authorization invalid", and the field is optional for pending
authorizations. The model now has `TimeOutPendingAuthorization` (`pending -> invalid`).

A third result corrected the translation's own comment. The property "a processing challenge is
eventually decided" holds even without fairness on the decisions. A retry (`processing ->
processing`, section 7.1.6: "the server may attempt to validate the challenge multiple times")
changes no state in this model, so it is a stutter, which `WF_vars(Next)` does not count as progress.

| Measurement | Result |
|---|---|
| `verify`, 2 instances | ok: 3 state rules, 3 properties, no deadlock, no use case that never runs |
| Ablation | cone 66,252 states, 0.13 s; cone and reduction 62,499 states, 0.12 s; symmetry changes nothing |
| Whole model, 2 instances | 16,563 states (10 ms) |
| Scaling | 197 states at 1 instance, 62,499 at 2; timeout at 300 s at 3 (65.6 million states), with or without symmetry |
| TLC 1.7.4 | same verdict on all 4 runs; same state count on the 3 cones TLC checked as printed; `ChallengeDecidedUnfair` was decided natively on the reduced cone (117 states) and by TLC on the whole model (16,563) |
| `--prove` | 2 of 3 rules proved for any number of rows; "an issued order has an authorization" is not inductive, and escalation leaves it `not decided` at 3 instances |

Data: [eval/data/acme-ablation.tsv](./eval/data/acme-ablation.tsv),
[acme-scaling.tsv](./eval/data/acme-scaling.tsv), [acme-tlc.tsv](./eval/data/acme-tlc.tsv).

**What remains.** The translation is still the authors' work. ACME is a protocol, not a business
lifecycle with many entities. Models written by modellers outside the project, from the same PRDs
(`samples/*/prd.md`) or from their own requirements, would complete the issue's second route for T9, "contributed case studies". That needs contributors from
outside the project.
