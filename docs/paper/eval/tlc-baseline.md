# Baseline: TLC beside the native checker (roadmap #594, T8)

This file records what GitHub Actions logs say about TLC and the native BFS checker run on
the same inputs. TLC cannot run in the container this file was written in, so every number
comes from CI logs. The log lines are in [`data/tlc-ci-lines.txt`](./data/tlc-ci-lines.txt);
`scripts/paper/tlc-baseline.py` turns them into the tables below, and
`python3 -I scripts/paper/tlc-baseline.py --check docs/paper/eval/tlc-baseline.md` checks that
the tables here are its output.

## Sources

| | Run A (used first) | Run B (repeat) |
|---|---|---|
| Workflow run | [46114833478](https://github.com/manji-0/rdra-ish-dsl/actions/runs/46114833478) | [46086823346](https://github.com/manji-0/rdra-ish-dsl/actions/runs/46086823346) |
| Event, branch | `workflow_dispatch`, main | `workflow_dispatch`, main |
| Commit | `1d69695d7ff38b5665cebb217ecdc7f58091e4d3` (merge of #564) | `9857092ae33cd9c1dc4b1812a28cdba9b79a720e` (merge of #544) |
| Started | 2026-11-28 06:03 UTC | 2026-11-28 00:14 UTC |
| Run conclusion | failure: only the `check` job's step "no test a pull request runs takes over 10 s" failed | success |
| `formal-verify` job | 140886222125, success | 140798265053, success |
| `engine-equivalence` job | 140886222137, success | not used |
| Runner | `ubuntu-latest` (GitHub-hosted) | `ubuntu-latest` (GitHub-hosted) |
| TLC | 1.8.0 on JDK 25, from the flake's devShell (`tlaplus-1.8.0-jdk25`) | same |
| Binary | `target/ci-checked/rdra-ish` (`--profile ci-checked`) | same |

Run A is the newest main run whose `formal-verify` and `engine-equivalence` jobs succeeded.
Its overall conclusion is `failure` because of the test-time gate of the `check` job, which
runs no TLC. Run B is the run the task named; it is used only as a repeat of the
`formal-verify` numbers. Commit `1d69695` is an ancestor of `9e4a123`, the tree this file was
written on.

## What the logs contain, and what they do not

The per-cone numbers this baseline was meant to hold (native states, TLC distinct and
generated states, TLC and native time per cone) are **not in the CI logs**:

- `scripts/verify-samples.sh` captures each `verify` run's output in a temporary file and
  prints one line per run: verdict against the `// expect` header, root, flags, wall time and
  peak RSS (`measure` and the `printf` at the end of the loop). It prints the output itself
  only on a mismatch. So the `Cone_<check> ...: ok (<n> states)` lines of the native checker
  and the `tlc: Cone_<check> ...: ok (<n> states, <t> s, -Xmx..., <w> workers)` lines of TLC
  never reach the log.
- `reduction-diff.py run` prints one line per seed (`same` and the seed's wall time) and a
  JSON summary.
- `engine_equivalence` and `engine_corpus` are `cargo test` binaries; a passing test prints
  only `... ok`. `a_bfs_and_tlc_reach_the_same_states_and_verdicts` asserts that TLC's
  distinct-state count and graph equal BFS's on every compared cone, but prints neither.

So the tables below hold what the logs do give: per `verify --with-tlc` run, the agreement
with the header and the wall time and peak RSS of the native checker and TLC together; per
random model, agreement; per test binary, pass counts. There is no TLC-only or native-only
time for the same run, so no time ratio between the engines comes from these logs.

Where a state count would come from, if recorded:

- TLC's `tlc:` line prints TLC's **distinct** states (`tlc_output.rs::distinct_states`,
  `verify/tlc.rs`). TLC's generated-state count is parsed nowhere and printed nowhere by
  `verify`.
- The native line prints the states BFS stored for the cone (orbit representatives under
  `--symmetry always`; the samples run with the default, `never`).

To fill the per-cone table, one of these would be needed: a CI step (or a `verify-samples.sh`
option) that prints the `Cone_`/`tlc:` lines of each TLC run; the outputs uploaded as an
artifact; or a machine where TLC runs, running `verify --with-tlc` on the eight runs of
Table 1 at their header flags. This file does not make that change.

## Tables

`Agrees with header` means `verify-samples.sh` printed `ok`: the exit status, the
`tlc_result:` line and the set of error names match the `// expect` header. A disagreement
between the engines prints `error[EngineDisagreement]` and makes both result lines
`tool_error`, which no header expects, so `ok` also means the engines did not disagree on any
check both decided.

<!-- tlc-baseline.py: begin -->

Table 1. `verify --with-tlc` runs of `verify-samples.sh` (native checker and TLC in one process tree; wall time and peak RSS cover both).

| Root | Flags beyond the root | Agrees with header | Wall s, run 46114833478 (`1d69695`) | Peak RSS MB | Wall s, run 46086823346 (`9857092`) | Peak RSS MB |
|---|---|---|---:|---:|---:|---:|
| samples/clinic-ops | (header default) | yes | 24.79 | 699 | 25.46 | 720 |
| samples/patent-ops | (header default) | yes | 23.84 | 651 | 21.88 | 644 |
| samples/food-permit-ops | (header default) | yes | 22.44 | 814 | 20.86 | 812 |
| samples/insurance-claim-ops | (header default) | yes | 105.98 | 1170 | 104.06 | 1176 |
| samples/oidc-auth | `--instance-count 1 --prove --deny-undecided` | yes | 49.36 | 500 | 46.07 | 499 |
| samples/oidc-auth | `--deny-undecided --entity BackchannelRequest --entity DeviceAuthorization --entity LogoutNotice --entity SigningKey` | yes | 1.25 | 179 | 1.22 | 180 |
| samples/formal-verification/partial_scope.rdra | `--entity Order` | yes | 0.29 | 93 | 0.24 | 93 |
| samples/formal-verification/counting_rules.rdra | `--instances Loan=4` | yes | 1.48 | 121 | 1.41 | 121 |
| **Total** | | | **229.43** |  | **221.20** | |

Table 2. All runs of the step.

| CI run | Roots | `verify` runs with TLC | `verify` runs native only | `check` runs | Mismatches | Summary line |
|---|---:|---:|---:|---:|---:|---|
| 46114833478 (`1d69695`) | 40 | 8 | 35 | 40 | 0 | `verify-samples: 40 roots, 83 runs, 0 mismatches` |
| 46086823346 (`9857092`) | 40 | 8 | 35 | 40 | 0 | `verify-samples: 40 roots, 83 runs, 0 mismatches` |

Table 3. `reduction-diff.py run --with-tlc` on the 45 fixed main seeds.

| CI run | Seeds compared | Seeds that reduce a cone | Nested | At 3 instances | `same` | Diverged | Disagreed (`EngineDisagreement`) | Sum of seed wall s | Longest seed s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 46114833478 (`1d69695`) | 45 | 33 | 12 | 10 | 45 | 0 | 0 | 650.5 | 67.5 (seed 38) |
| 46086823346 (`9857092`) | 45 | 33 | n/a | 10 | 45 | 0 | 0 | 619.3 | 63.9 (seed 38) |

Table 4. TLC test binaries of the `engine-equivalence` job.

| CI run | Test binary | Passed | Failed | Ignored | Wall s |
|---|---|---:|---:|---:|---:|
| 46114833478 (`1d69695`) | `engine_equivalence` | 49 | 0 | 1 | 699.75 |
| 46114833478 (`1d69695`) | `engine_corpus` | 8 | 0 | 0 | 318.48 |

<!-- tlc-baseline.py: end -->

The roots in Table 1 are the five of `scripts/tlc-roots.txt` (the roots with a
`VERIFY_FALLBACK` cone in `engine_equivalence`) and the two flagged header lines elsewhere
(`partial_scope.rdra --entity Order`, `counting_rules.rdra --instances Loan=4`). The other 35
`verify` runs of the step run native only (label `(native)` in the log). Between the two runs,
wall times of the runs over one second differ by at most 9% (patent-ops 23.84 s against
21.88 s), and the totals by 3.7%.

### Reading the numbers

- **Agreement.** In run A, 8 of 8 `verify --with-tlc` runs on samples, 45 of 45 random models
  (each run reduced and unreduced, each with TLC), the 49 tests of `engine_equivalence` that
  ran, and the 8 tests of `engine_corpus` passed. No log line reports a disagreement between
  the engines. Run B gives the same counts for the steps it was read for.
- **Cones.** The number of cones TLC checked in these runs is not in the logs. The tests that
  compare state counts (`a_bfs_and_tlc_reach_the_same_states_and_verdicts`, every cone of the
  40 sample roots at 1 and 2 instances with the exceptions that
  [tlc-agreement.md, "The sample comparison"](../../theory/tlc-agreement.md#the-sample-comparison)
  lists) pass without printing them.
- **Time.** The 229 s of Table 1 is the native checker and TLC together. The only side-by-side
  wall times in the repository are older and from another machine (claims rows T7 and T8 of
  [evidence/measurements.md](../evidence/measurements.md): TLC 1.7.4, macOS, before v3.0.0).
  They are not a baseline at this commit. The `shadow` job's native-only run of the same
  samples (job 140886222162 of run A) is not usable as the native column: its binary compares
  every fast path with its reference twin, and it took longer than the TLC run on some roots
  (food-permit-ops 47.02 s native-with-twins against 22.44 s with TLC).

## Symmetry sets in TLC's runs

TLC ran **without** symmetry sets. The printer emits no `SYMMETRY` line in any `.cfg`
(`crates/rdra-ish-emit/src/tla/` contains no `SYMMETRY`; the only `Permutations` there is in
the list of TLC standard-module names the printer must not reuse, `names.rs`). The reasons, from
[instance-symmetry.md, "TLC and engine agreement"](../../design/instance-symmetry.md#tlc-and-engine-agreement):

- Slots are integers (`<E>_Ids == 1..InstanceCount`), not model values, and a create takes
  the lowest absent slot through `FirstAbsent` (`module.rs`: `\A j \in DOMAIN ex : j < i =>
  ex[j] # "absent"`). No permutation of all slots preserves that order, and TLC does not check
  that a spec is symmetric under the set it is given, so a `SYMMETRY` set would make TLC
  unsound on the `FirstAbsent` asymmetry of #212.
- TLC's documentation warns that liveness checking under symmetry can miss violations.

The native checker's symmetry (`--symmetry always`) permutes only the slots that are present
in a state (`G_s` fixes absent slots), which keeps `FirstAbsent` sound. TLC's runs therefore
explore each module without symmetry reduction, and serve as an independent check of the
native symmetric run rather than a copy of it. A "TLC with symmetry sets" column of T8 cannot
be produced for these specs without changing how slots are modelled.

## Which system each engine checks

- **Safety cones.** `verify --with-tlc` prints each safety cone's module from the cone as
  `verify` checks it (`verify/jobs.rs::cone_jobs`, `ts.reduced_cone_in`): reduced by its
  independent sub-lifecycle (#74) when that applies, with the quotient's `Rep_`/`Succ_`/`Rise`
  tables computed in Rust and printed into the module. TLC explores that module by its own
  BFS. So on a reduced cone TLC and the native checker explore the same reduced system, and
  TLC's agreement says nothing independent about the reduction itself; the step-by-step check
  of the reduction against its unreduced cone (`tlc_refinement_holds_on_every_reduced_cone_of_the_corpus`)
  runs on the corpus only ([tlc-agreement.md, "The reduction, step by step"](../../theory/tlc-agreement.md#the-reduction-step-by-step)).
- **Property cones.** `Cone_<P>` is the reduced cone (or the cone, when nothing reduces);
  `Cone_<P>_Full` and `Cone_<P>_WF` are printed from the unreduced cone. Runs are paired by the
  system they decide (`RunOn`). The native `WF_vars(Next)` run on the reduced cone
  (`decide_liveness_reduced`) has no TLC counterpart and meets TLC's `_WF` run only in the final
  verdict ([tlc-agreement.md, §2](../../theory/tlc-agreement.md#2-the-agreement-rules)).
- **Symmetry.** None of the runs in these logs used `--symmetry always`, so a native state
  count and a TLC count of the same cone, if printed, would count the same system. Under
  `--symmetry always` the native count would be of orbits and TLC's of states.
- **Coverage gaps.** The 13 `VERIFY_FALLBACK` cones of oidc-auth meet no TLC run at 2
  instances; of the other four roots' 12 fallback cones, only the 5 cones of invariants or
  `after` assertions get a TLC run here (tlc-agreement.md, "`verify --with-tlc` on the sample
  roots").

## Encoding effort

rdra-ish prints the TLA+ itself; the user writes none. Lines (`wc -l`) at `9e4a123`:

| File | Lines | Role |
|---|---:|---|
| `crates/rdra-ish-emit/src/tla/mod.rs` | 316 | entry points, print modes |
| `crates/rdra-ish-emit/src/tla/module.rs` | 1,278 | module and cfg printer |
| `crates/rdra-ish-emit/src/tla/names.rs` | 571 | TLA+ identifiers, reserved names |
| `crates/rdra-ish-emit/src/tla/pred.rs` | 233 | predicates |
| `crates/rdra-ish-emit/src/tla/refine.rs` | 234 | refinement module (corpus check) |
| `crates/rdra-ish-emit/src/tla/tests.rs` | 1,464 | tests |
| **Printer, without tests** | **2,632** | |
| `crates/rdra-ish-cli/src/verify/tlc.rs` | 910 | launching and scheduling TLC |
| `crates/rdra-ish-cli/src/verify/tlc_tool.rs` | 141 | finding TLC |
| `crates/rdra-ish-cli/src/tlc_output.rs` | 1,116 | parsing TLC's output and traces |
| `crates/rdra-ish-cli/src/tlc_replay.rs` | 131 | replaying TLC traces through BFS |
| `crates/rdra-ish-cli/src/tlc_env.rs` | 200 | heap and environment |
| `crates/rdra-ish-cli/src/tlc_batch.rs` | 377 | batch JVM for the tests |

The CLI files may hold inline tests; their counts are whole files.

## Local run with TLC: per-cone states, verdicts and times

The CI logs above hold no per-cone numbers. This section adds them from a local run. TLC 1.7.4
comes from nixpkgs (`nix shell nixpkgs#tlaplus`; the flake's 1.8.0 build needs GitHub access that
this machine lacks). docs/theory lists 1.7.4 as a supported version. `scripts/paper/tlc-local.py`
runs `verify SPEC --with-tlc --memory 12GiB` and `verify SPEC` without TLC, both at the default
`RDRA_JOBS` on the 4-core machine. It pairs every native cone line with TLC's line for the same
cone. Data: [data/tlc-local.tsv](./data/tlc-local.tsv). Main at `9e4a123`.

**Agreement.** Both engines decided 50 cones and whole-model property runs. On all 50 they report
the same verdict and the same number of states. TLC also ran 36 entity-cone state models
(412,613 states in all), which check deadlocks and witnesses, and found what the native checker
found. The one difference in the `result` lines is expected. On insurance-claim-ops the native
checker reports the sample's expected deadlock (`Deadlock_ClaimCase_status_assessed`), while
`tlc_result` is `ok`. TLC's deadlock check is the other reading of D25 (a state with no successor),
and claim T6 records it as one-sided.

**What the state counts compare.** Every cone that TLC checks is the module that `verify` prints
for it: a reduced cone is printed reduced, with the quotient tables, and an orbit run is not
printed. So equal counts confirm that the two engines read the printed system alike. They do not
test the reduction, whose independent tests are the reduced-against-unreduced comparisons
([ablation.md](./ablation.md); `reduction-diff.py` in CI). Without the reduction, the native
checker does not finish four of the domain models in 300 s. TLC would explore at least the same
unreduced cones, since `engine_equivalence` asserts equal graphs on unreduced cones.

**Time.** TLC's time is the sum of its per-cone times, as `verify` prints them. Each includes a JVM
start of about 0.7 s. `verify` runs TLC jobs beside the native checker, so the wall time of
`verify --with-tlc` is less than the summed TLC time.

| Model | Cones compared | States (both engines) | TLC time, summed (s) | `verify --with-tlc` wall (s) | `verify` wall, native only (s) |
|---|--:|--:|--:|--:|--:|
| ec-site | 1 | 82 | 0.7 | 2.2 | 0.01 |
| personal-info | 2 | 26 | 1.6 | 2.1 | 0.01 |
| incremental-order | 1 | 9 | 0.7 | 2.0 | 0.01 |
| patent-ops | 9 | 1,684,427 | 55.5 | 25.0 | 1.6 |
| clinic-ops | 11 | 135,583 | 33.9 | 23.6 | 4.9 |
| food-permit-ops | 8 | 47,200 | 23.9 | 23.0 | 7.2 |
| insurance-claim-ops | 10 | 2,116,505 | 211.6 | 88.8 | 16.0 |
| oidc-auth (1 instance) | 8 | 111,376 | 19.5 | 38.2 | 3.2 |

On the domain models, `verify` with TLC beside it takes 3 to 16 times the wall time of the native
run alone. On patent-ops, TLC spends 55.5 s on cones that the native checker decides, with
everything else, in 1.6 s. The native run's wall time also covers the entity cones, the
sub-lifecycle runs and the whole-model property runs, so per-cone native time is lower still. A
per-state comparison would need per-cone native times, which `verify` does not print. The native
checker stores states exactly and runs several cones at once, each on several threads (`RDRA_JOBS`
defaults to the core count). TLC runs with fingerprints and 1 worker per cone (2 for the
whole-model runs), as its lines print.

**TLC with symmetry sets.** Not measured, and not sound here. The printed modules use ordered integer
slots (`1..InstanceCount`) and create in the lowest absent slot (`FirstAbsent`). A `SYMMETRY`
declaration over those slots would merge states that the creation step tells apart. The corpus
case `presence_first_absent_asymmetry` shows a verdict that changes, and TLC's documentation
warns that liveness checking under symmetry can miss violations.

**Alloy, Apalache.** Not run. An encoding of these models in Alloy 6 or Apalache would have to be
written by hand. The TLA+ printer alone is 2,632 lines of Rust, which bounds the effort from below.

### Table

| Model | Cone | Native | Native states | TLC | TLC states | TLC time (s) |
|---|---|---|--:|---|--:|--:|
| samples/ec-site | Cone_Unique_Payment_Order | ok | 82 | ok | 82 | 0.7 |
| samples/ec-site | StateModel_Order | - | - | state model | 82 | - |
| samples/personal-info | Cone_Unique_PersonalInfo_UserAccount | ok | 1 | ok | 1 | 0.8 |
| samples/personal-info | Cone_Unique_PasswordCredential_UserAccount | ok | 25 | ok | 25 | 0.8 |
| samples/personal-info | StateModel_UserAccount | - | - | state model | 16 | - |
| samples/incremental-order/step-7-business-rules/src | Cone_Forbidden_Store_0 | ok | 9 | ok | 9 | 0.7 |
| samples/incremental-order/step-7-business-rules/src | StateModel_Store | - | - | state model | 9 | - |
| samples/patent-ops | Cone_Forbidden_DraftingOrder_0 | ok | 745 | ok | 745 | 1.1 |
| samples/patent-ops | Cone_Forbidden_PatentApplication_1 | ok | 47593 | ok | 47593 | 5.2 |
| samples/patent-ops | Cone_Forbidden_InventionDisclosure_2 | ok | 931 | ok | 931 | 1.1 |
| samples/patent-ops | Cone_Forbidden_OfficeAction_3 | ok | 1341707 | ok | 1341707 | 22.8 |
| samples/patent-ops | Cone_Forbidden_Patent_4 | ok | 202569 | ok | 202569 | 10.1 |
| samples/patent-ops | Cone_Inv_InventorReward_3 | ok | 87 | ok | 87 | 1.0 |
| samples/patent-ops | Cone_Unique_PatentApplication_DraftingOrder | ok | 761 | ok | 761 | 1.2 |
| samples/patent-ops | Cone_Unique_Patent_PatentApplication | ok | 15017 | ok | 15017 | 2.3 |
| samples/patent-ops | Cone_GrantEnds | ok | 75017 | ok | 75017 | 10.7 |
| samples/patent-ops | StateModel_DraftingOrder | - | - | state model | 745 | - |
| samples/patent-ops | StateModel_InventionDisclosure | - | - | state model | 931 | - |
| samples/patent-ops | StateModel_InventorReward | - | - | state model | 87 | - |
| samples/clinic-ops | Cone_Forbidden_ClaimStatement_0 | ok | 223 | ok | 223 | 1.3 |
| samples/clinic-ops | Cone_Inv_Appointment_0 | ok | 15374 | ok | 15374 | 4.7 |
| samples/clinic-ops | Cone_Inv_Appointment_1 | ok | 15374 | ok | 15374 | 4.0 |
| samples/clinic-ops | Cone_Inv_Encounter_2 | ok | 85154 | ok | 85154 | 9.8 |
| samples/clinic-ops | Cone_Inv_ClinicalOrder_3 | ok | 250 | ok | 250 | 1.8 |
| samples/clinic-ops | Cone_Inv_Prescription_4 | ok | 450 | ok | 450 | 2.0 |
| samples/clinic-ops | Cone_Inv_ClaimStatement_5 | ok | 223 | ok | 223 | 1.3 |
| samples/clinic-ops | Cone_Unique_PatientProfile_PatientAccount | ok | 3 | ok | 3 | 1.3 |
| samples/clinic-ops | Cone_Unique_Encounter_Appointment | ok | 18499 | ok | 18499 | 4.8 |
| samples/clinic-ops | Cone_Unique_AccountBalance_PatientAccount | ok | 1 | ok | 1 | 1.1 |
| samples/clinic-ops | Cone_Unique_FollowUpMessage_CarePlan | ok | 32 | ok | 32 | 1.8 |
| samples/clinic-ops | StateModel_CarePlan | - | - | state model | 381 | - |
| samples/clinic-ops | StateModel_ClaimStatement | - | - | state model | 315 | - |
| samples/clinic-ops | StateModel_ClinicalOrder | - | - | state model | 250 | - |
| samples/clinic-ops | StateModel_Encounter | - | - | state model | 85154 | - |
| samples/clinic-ops | StateModel_IntakePacket | - | - | state model | 245 | - |
| samples/clinic-ops | StateModel_PaymentTransaction | - | - | state model | 78752 | - |
| samples/clinic-ops | StateModel_Prescription | - | - | state model | 1690 | - |
| samples/food-permit-ops | Cone_Forbidden_Disposition_0 | ok | 174 | ok | 174 | 1.7 |
| samples/food-permit-ops | Cone_Forbidden_BusinessPermit_4 | ok | 243 | ok | 243 | 1.5 |
| samples/food-permit-ops | Cone_Inv_Disposition_0 | ok | 23034 | ok | 23034 | 4.8 |
| samples/food-permit-ops | Cone_Inv_PermitApplication_1 | ok | 5885 | ok | 5885 | 3.8 |
| samples/food-permit-ops | Cone_Inv_PermitApplication_2 | ok | 6125 | ok | 6125 | 3.3 |
| samples/food-permit-ops | Cone_MultiForbidden_BusinessPermit_1 | ok | 613 | ok | 613 | 1.1 |
| samples/food-permit-ops | Cone_AfterAssert_SuspendBusiness_0 | ok | 10883 | ok | 10883 | 5.6 |
| samples/food-permit-ops | Cone_HygieneManagerEventuallyAppointed | ok | 243 | ok | 243 | 2.1 |
| samples/food-permit-ops | StateModel_BusinessNotification | - | - | state model | 43 | - |
| samples/food-permit-ops | StateModel_ChangeNotice | - | - | state model | 3032 | - |
| samples/food-permit-ops | StateModel_Consultation | - | - | state model | 157 | - |
| samples/food-permit-ops | StateModel_Inspection | - | - | state model | 23601 | - |
| samples/food-permit-ops | StateModel_MonitoringPlan | - | - | state model | 7 | - |
| samples/food-permit-ops | StateModel_SiteVisit | - | - | state model | 55 | - |
| samples/food-permit-ops | StateModel_SuccessionNotice | - | - | state model | 1640 | - |
| samples/insurance-claim-ops | Cone_Forbidden_Complaint_2 | ok | 483 | ok | 483 | 1.5 |
| samples/insurance-claim-ops | Cone_Forbidden_ClaimCase_3 | ok | 63823 | ok | 63823 | 8.9 |
| samples/insurance-claim-ops | Cone_Forbidden_Claim_4 | ok | 633787 | ok | 633787 | 55.6 |
| samples/insurance-claim-ops | Cone_Forbidden_RepairEstimate_5 | ok | 441 | ok | 441 | 1.6 |
| samples/insurance-claim-ops | Cone_MultiForbidden_JibaisekiSurvey_2 | ok | 65 | ok | 65 | 1.5 |
| samples/insurance-claim-ops | Cone_MultiForbidden_Payment_3 | ok | 783427 | ok | 783427 | 59.2 |
| samples/insurance-claim-ops | Cone_MultiForbidden_RepairEstimate_4 | ok | 65 | ok | 65 | 1.3 |
| samples/insurance-claim-ops | Cone_MultiForbidden_Subrogation_7 | ok | 255 | ok | 255 | 2.8 |
| samples/insurance-claim-ops | Cone_ClaimEventuallyDecided | ok | 633787 | ok | 633787 | 76.4 |
| samples/insurance-claim-ops | Cone_SubrogationEnds | ok | 372 | ok | 372 | 2.8 |
| samples/insurance-claim-ops | StateModel_Complaint | - | - | state model | 39205 | - |
| samples/insurance-claim-ops | StateModel_JibaisekiSurvey | - | - | state model | 189 | - |
| samples/insurance-claim-ops | StateModel_RepairEstimate | - | - | state model | 441 | - |
| samples/insurance-claim-ops | StateModel_Subrogation | - | - | state model | 372 | - |
| samples/oidc-auth --instance-count 1 | Cone_Forbidden_AuthorizationRequest_0 | ok | 8 | ok | 8 | 0.9 |
| samples/oidc-auth --instance-count 1 | Cone_Forbidden_Interaction_1 | ok | 27013 | ok | 27013 | 3.7 |
| samples/oidc-auth --instance-count 1 | Cone_Forbidden_BackchannelRequest_3 | ok | 35 | ok | 35 | 0.9 |
| samples/oidc-auth --instance-count 1 | Cone_MultiForbidden_LogoutNotice_4 | ok | 10 | ok | 10 | 0.9 |
| samples/oidc-auth --instance-count 1 | Cone_Quantifier_Grant_0 | ok | 30277 | ok | 30277 | 4.6 |
| samples/oidc-auth --instance-count 1 | Cone_Quantifier_DeviceAuthorization_1 | ok | 7 | ok | 7 | 0.7 |
| samples/oidc-auth --instance-count 1 | Cone_Unique_Grant_AuthorizationRequest | ok | 27013 | ok | 27013 | 3.9 |
| samples/oidc-auth --instance-count 1 | Cone_Unique_AuthorizationCode_Grant | ok | 27013 | ok | 27013 | 3.9 |
| samples/oidc-auth --instance-count 1 | StateModel_AccessToken | - | - | state model | 30277 | - |
| samples/oidc-auth --instance-count 1 | StateModel_AuthorizationCode | - | - | state model | 30277 | - |
| samples/oidc-auth --instance-count 1 | StateModel_AuthorizationRequest | - | - | state model | 27013 | - |
| samples/oidc-auth --instance-count 1 | StateModel_BackchannelRequest | - | - | state model | 35 | - |
| samples/oidc-auth --instance-count 1 | StateModel_Client | - | - | state model | 5 | - |
| samples/oidc-auth --instance-count 1 | StateModel_Consent | - | - | state model | 27013 | - |
| samples/oidc-auth --instance-count 1 | StateModel_DeviceAuthorization | - | - | state model | 15 | - |
| samples/oidc-auth --instance-count 1 | StateModel_Grant | - | - | state model | 30277 | - |
| samples/oidc-auth --instance-count 1 | StateModel_LogoutNotice | - | - | state model | 14 | - |
| samples/oidc-auth --instance-count 1 | StateModel_OpSession | - | - | state model | 7 | - |
| samples/oidc-auth --instance-count 1 | StateModel_RefreshToken | - | - | state model | 30277 | - |
| samples/oidc-auth --instance-count 1 | StateModel_SigningKey | - | - | state model | 4 | - |

## Local run with TLC on every other sample root and every corpus case

The same script on the 31 `samples.txt` roots under `samples/formal-verification*/` and on the 91
cases of the engine corpus, each at its header's flags: 122 runs. Seven print no cone that both
engines decide: five corpus cases whose header expects the build to refuse the model (a conflicting
effect, a domain past 256 values, a default outside its column's values or range), one run under a
2 KiB memory limit, and the scoped sample `partial_scope.rdra`. The other 115 runs print output, and 106 of
them give the 179 cones decided by both engines. Data: [data/tlc-local-rest.tsv](./data/tlc-local-rest.tsv).

- **Verdicts.** All 179 cones get the same verdict from both engines.
- **State counts.** 157 of 179 are equal. The 22 that differ are of two kinds. 15 are counterexample
  runs, where each engine stops at its first violation, so the counts are stop points, not system
  sizes. 7 are property cones of the reduction corpus (`cone_reduced_*`, one of them capped by
  `--max-states 300`): `verify` prints the native count of the reduced or capped run, and TLC's count
  is that of the unreduced module it checks for the same property.
- **Result lines.** On 18 models the native `result` and the `tlc_result` differ. In each case the
  native checker fails a check that TLC does not decide: a deadlock in the sense of D25, an
  unwitnessed value, a `can_reach` goal (`OrderCanPay`, `OrderCanFinish`), or, under
  `--temporal-budget 0`, a property it leaves `not decided`. None of them is a cone both engines
  decided differently. A disagreement on such a cone would end the run as a `tool_error`.

**In total**, with the eight models above and the ACME model, the local runs compare 233 cones across
124 models, and the two engines give the same verdict on all 233.

### Table

| Model | Cone | Native | Native states | TLC | TLC states | TLC time (s) |
|---|---|---|--:|---|--:|--:|
| samples/formal-verification/after_assert_unmet.rdra | Cone_AfterAssert_DeliverOrder_0 | counterexample | 31 | counterexample | 31 | 1.6 |
| samples/formal-verification/after_assert_unmet.rdra | StateModel_Order | - | - | state model | 31 | - |
| samples/formal-verification/can_reach_met.rdra | StateModel_Order | - | - | state model | 273 | - |
| samples/formal-verification/can_reach_unmet.rdra | StateModel_Order | - | - | state model | 273 | - |
| samples/formal-verification/check_met.rdra | Cone_Forbidden_CartLine_0 | ok | 7 | ok | 7 | 0.7 |
| samples/formal-verification/check_unmet.rdra | Cone_Check_CartLine_qty_0 | counterexample | 7 | counterexample | 7 | 1.4 |
| samples/formal-verification/cross_order_payment.rdra | Cone_MultiForbidden_Order_0 | ok | 13 | ok | 13 | 0.7 |
| samples/formal-verification/cross_order_payment.rdra | StateModel_Order | - | - | state model | 13 | - |
| samples/formal-verification/cross_order_payment_split.rdra | Cone_MultiForbidden_Order_0 | counterexample | 31 | counterexample | 31 | 1.4 |
| samples/formal-verification/cross_order_payment_split.rdra | StateModel_Order | - | - | state model | 31 | - |
| samples/formal-verification/cross_order_payment_split.rdra | StateModel_Payment | - | - | state model | 31 | - |
| samples/formal-verification/deadlock.rdra | StateModel_Order | - | - | state model | 13 | - |
| samples/formal-verification/event_order.rdra | Cone_AfterAssert_IssueCert_0 | ok | 19 | ok | 19 | 0.7 |
| samples/formal-verification/event_order.rdra | StateModel_CertificateOrder | - | - | state model | 7 | - |
| samples/formal-verification/int_stock.rdra | Cone_Forbidden_Item_0 | ok | 21 | ok | 21 | 0.8 |
| samples/formal-verification/int_stock.rdra | Cone_StockCoversSelling | ok | 21 | ok | 21 | 0.8 |
| samples/formal-verification/int_stock.rdra | StateModel_Item | - | - | state model | 21 | - |
| samples/formal-verification/min_card_met.rdra | Cone_MinCard_OrderLine_Order | ok | 4 | ok | 4 | 0.7 |
| samples/formal-verification/min_card_unmet.rdra | Cone_MinCard_OrderLine_Order | counterexample | 2 | counterexample | 11 | 1.4 |
| samples/formal-verification/none_any_child.rdra | Cone_Unique_Invoice_Order | ok | 25 | ok | 25 | 0.7 |
| samples/formal-verification/none_any_child.rdra | StateModel_Invoice | - | - | state model | 109 | - |
| samples/formal-verification/none_any_child.rdra | StateModel_Order | - | - | state model | 7 | - |
| samples/formal-verification/none_any_child_bypassed.rdra | Cone_Unique_Invoice_Order | counterexample | 14 | counterexample | 30 | 1.4 |
| samples/formal-verification/none_any_child_bypassed.rdra | StateModel_Invoice | - | - | state model | 154 | - |
| samples/formal-verification/none_any_child_bypassed.rdra | StateModel_Order | - | - | state model | 7 | - |
| samples/formal-verification/now_coupon.rdra | Cone_Forbidden_Coupon_0 | counterexample | 5 | counterexample | 18 | 1.4 |
| samples/formal-verification/now_coupon.rdra | StateModel_Coupon | - | - | state model | 7 | - |
| samples/formal-verification/one_to_one_shared.rdra | Cone_Unique_Shipment_Order | counterexample | 7 | counterexample | 23 | 1.4 |
| samples/formal-verification/one_to_one_shared.rdra | StateModel_Order | - | - | state model | 7 | - |
| samples/formal-verification/order.rdra | Cone_Forbidden_Order_0 | ok | 31 | ok | 31 | 0.9 |
| samples/formal-verification/order.rdra | Cone_PaidLeadsToShipped | not decided | 31 | not decided | 31 | 1.8 |
| samples/formal-verification/order.rdra | Cone_EventuallyTerminal | not decided | 31 | not decided | 31 | 1.8 |
| samples/formal-verification/order.rdra | RdraSpec_PaidLeadsToShipped | ok | 31 | ok | 31 | 1.0 |
| samples/formal-verification/order.rdra | RdraSpec_EventuallyTerminal | ok | 31 | ok | 31 | 1.0 |
| samples/formal-verification/order.rdra | StateModel_Order | - | - | state model | 31 | - |
| samples/formal-verification/quantifier_none.rdra | Cone_Quantifier_Cert_0 | counterexample | 3 | counterexample | 21 | 1.4 |
| samples/formal-verification/quantifier_none.rdra | StateModel_Assign | - | - | state model | 7 | - |
| samples/formal-verification/quantifier_none.rdra | StateModel_Cert | - | - | state model | 7 | - |
| samples/formal-verification/quantifier_guard.rdra | Cone_Quantifier_ClientCertificate_0 | ok | 65 | ok | 65 | 0.7 |
| samples/formal-verification/quantifier_guard.rdra | StateModel_ClientCertificate | - | - | state model | 65 | - |
| samples/formal-verification/quantifier_guard.rdra | StateModel_TerminalCertAssignment | - | - | state model | 65 | - |
| samples/formal-verification/split_run_order.rdra | Cone_MultiForbidden_Claim_0 | ok | 82 | ok | 82 | 0.9 |
| samples/formal-verification/split_run_order.rdra | Cone_Ends | ok | 82 | ok | 82 | 1.0 |
| samples/formal-verification/split_run_order.rdra | StateModel_Claim | - | - | state model | 82 | - |
| samples/formal-verification/split_run_order.rdra | StateModel_Settlement | - | - | state model | 82 | - |
| samples/formal-verification/temporal_fair.rdra | Cone_GrantEnds | ok | 43 | ok | 43 | 0.9 |
| samples/formal-verification/temporal_fair.rdra | Cone_GrantEndsUnfair | counterexample | 43 | counterexample | 43 | 1.7 |
| samples/formal-verification/temporal_fair.rdra | StateModel_Application | - | - | state model | 43 | - |
| samples/formal-verification/temporal_along.rdra | Cone_CapturedPaid | ok | 98 | ok | 98 | 0.9 |
| samples/formal-verification/temporal_along.rdra | Cone_CapturedPaidAnyOrder | counterexample | 98 | counterexample | 98 | 0.9 |
| samples/formal-verification/temporal_along.rdra | StateModel_Order | - | - | state model | 98 | - |
| samples/formal-verification/temporal_along.rdra | StateModel_Payment | - | - | state model | 98 | - |
| samples/formal-verification/order_stability.rdra | Cone_ShippedStaysShipped | - | - | ok | 57 | 1.2 |
| samples/formal-verification/order_stability.rdra | Cone_CancelledStaysCancelled | - | - | counterexample | 8 | 0.8 |
| samples/formal-verification/order_stability.rdra | Cone_AmountKeptOnceApproved | - | - | ok | 211 | 1.1 |
| samples/formal-verification/order_stability.rdra | Cone_AmountKeptOnceDecided | - | - | counterexample | 35 | 1.1 |
| samples/formal-verification/order_stability.rdra | Cone_ShippedAfterPaid | - | - | ok | 57 | 0.8 |
| samples/formal-verification/order_stability.rdra | Cone_ShippedAfterInvoiced | - | - | counterexample | 23 | 1.1 |
| samples/formal-verification/order_stability.rdra | StateModel_Order | - | - | state model | 813 | - |
| samples/formal-verification/temporal_unmet.rdra | Cone_NeverShipped | counterexample | 31 | counterexample | 31 | 0.9 |
| samples/formal-verification/temporal_unmet.rdra | Cone_PendingLeadsToDelivered | counterexample | 31 | counterexample | 31 | 1.7 |
| samples/formal-verification/temporal_unmet.rdra | StateModel_Order | - | - | state model | 31 | - |
| samples/formal-verification/untriggered_sets.rdra | Cone_Forbidden_Order_0 | counterexample | 21 | counterexample | 21 | 1.5 |
| samples/formal-verification/untriggered_sets.rdra | StateModel_Order | - | - | state model | 21 | - |
| samples/formal-verification/unwitnessed_state.rdra | Cone_Forbidden_Order_0 | ok | 13 | ok | 13 | 0.7 |
| samples/formal-verification/unwitnessed_state.rdra | StateModel_Order | - | - | state model | 13 | - |
| samples/formal-verification/unique_double_booking.rdra | Cone_Unique_Booking_room_id_slot | counterexample | 6 | counterexample | 21 | 1.5 |
| samples/formal-verification/unique_booking_guarded.rdra | Cone_Unique_Booking_room_id_slot | ok | 17 | ok | 17 | 0.8 |
| samples/formal-verification/counting_rules.rdra | Cone_Quantifier_Member_0 | ok | 99 | ok | 99 | 0.8 |
| samples/formal-verification/counting_rules.rdra | StateModel_Loan | - | - | state model | 99 | - |
| samples/formal-verification/counting_rules.rdra | StateModel_Member | - | - | state model | 35 | - |
| samples/formal-verification-fail/order.rdra | Cone_Inv_Order_0 | counterexample | 7 | counterexample | 7 | 1.5 |
| samples/formal-verification-fail/order.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cap_temporal_budget_zero.rdra --temporal-budget 0 | Cone_PaidShipsUnfair | not decided | 13 | not decided | 13 | 1.5 |
| crates/rdra-ish-cli/tests/engine_corpus/cap_temporal_budget_zero.rdra --temporal-budget 0 | Cone_PaidShips | ok | 13 | ok | 13 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cap_temporal_budget_zero.rdra --temporal-budget 0 | StateModel_Order | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cap_temporal_budget_zero.rdra --temporal-budget 0 | StateModel_Ticket | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_always_frees_slots.rdra | Cone_NeverD | not decided | 21 | not decided | 21 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_always_frees_slots.rdra | RdraSpec_NeverD | ok | 11 | ok | 11 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_always_frees_slots.rdra | StateModel_Order | - | - | state model | 21 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_copy_from_parent.rdra | Cone_IssueEventually | ok | 29 | ok | 29 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_copy_from_parent.rdra | Cone_IssueEventuallyPlain | not decided | 29 | not decided | 29 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_copy_from_parent.rdra | RdraSpec_IssueEventuallyPlain | ok | 29 | ok | 29 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_copy_from_parent.rdra | StateModel_Permit | - | - | state model | 29 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_entity_mark_left_out.rdra | StateModel_Notice | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_entity_mark_left_out.rdra | StateModel_Order | - | - | state model | 11 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_entity_mark_left_out.rdra | StateModel_Payment | - | - | state model | 11 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra | Cone_Forbidden_Order_0 | counterexample | 477 | counterexample | 477 | 1.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra | StateModel_Order | - | - | state model | 477 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra | StateModel_Ticket | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra | StateModel_Voucher | - | - | state model | 81 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_handler_mark_left_out.rdra | Cone_ShipsUnfair | not decided | 13 | not decided | 13 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_handler_mark_left_out.rdra | Cone_ShipsFair | counterexample | 57 | counterexample | 57 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_handler_mark_left_out.rdra | RdraSpec_ShipsUnfair | counterexample | 57 | counterexample | 57 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_handler_mark_left_out.rdra | StateModel_Order | - | - | state model | 57 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_independent_loop.rdra | Cone_PaidShipsUnfair | not decided | 13 | not decided | 13 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_independent_loop.rdra | Cone_PaidShips | ok | 13 | ok | 13 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_independent_loop.rdra | RdraSpec_PaidShipsUnfair | counterexample | 91 | counterexample | 91 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_independent_loop.rdra | StateModel_Order | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_independent_loop.rdra | StateModel_Ticket | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_outside_monotone.rdra | Cone_PaidShipsStamp | not decided | 13 | not decided | 13 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_outside_monotone.rdra | Cone_PaidShipsNotes | not decided | 13 | not decided | 13 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_outside_monotone.rdra | RdraSpec_PaidShipsStamp | ok | 3913 | ok | 3913 | 2.0 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_outside_monotone.rdra | RdraSpec_PaidShipsNotes | ok | 3913 | ok | 3913 | 1.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_outside_monotone.rdra | StateModel_Bill | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_outside_monotone.rdra | StateModel_Order | - | - | state model | 43 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_receipt_frees_slots.rdra | Cone_PendingPays | not decided | 7 | not decided | 7 | 1.3 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_receipt_frees_slots.rdra | RdraSpec_PendingPays | counterexample | 23 | counterexample | 23 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_receipt_frees_slots.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_class_loops.rdra | Cone_JobStarts | counterexample | 54 | counterexample | 1784 | 4.0 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_class_loops.rdra | Cone_JobStartsUnfair | counterexample | 54 | counterexample | 1784 | 3.8 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_class_loops.rdra | Cone_JobWaits | counterexample | 54 | counterexample | 1784 | 2.4 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_class_loops.rdra | StateModel_Gate | - | - | state model | 152 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_class_loops.rdra | StateModel_Job | - | - | state model | 54 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_class_loops.rdra | StateModel_Key | - | - | state model | 4 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_inner_class_loops.rdra --instance-count 1 | Cone_JobStarts | counterexample | 5 | counterexample | 14 | 2.2 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_inner_class_loops.rdra --instance-count 1 | StateModel_Gate | - | - | state model | 3 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_inner_class_loops.rdra --instance-count 1 | StateModel_Job | - | - | state model | 5 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_inner_class_loops.rdra --instance-count 1 | StateModel_Key | - | - | state model | 4 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_fair_enabled.rdra --instance-count 1 | Cone_JobStarts | ok | 8 | ok | 11 | 2.1 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_fair_enabled.rdra --instance-count 1 | StateModel_Gate | - | - | state model | 4 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_fair_enabled.rdra --instance-count 1 | StateModel_Job | - | - | state model | 8 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_unreached.rdra --instance-count 1 | Cone_SeenFinishes | ok | 10 | ok | 18 | 2.1 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_unreached.rdra --instance-count 1 | StateModel_Gate | - | - | state model | 6 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_unreached.rdra --instance-count 1 | StateModel_Job | - | - | state model | 10 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_no_loop_capped.rdra --max-states 300 | Cone_JobStarts | ok | 54 | ok | 326 | 2.6 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_no_loop_capped.rdra --max-states 300 | StateModel_Gate | - | - | state model | 36 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_no_loop_capped.rdra --max-states 300 | StateModel_Job | - | - | state model | 54 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_names_a_dropped_new_row.rdra | Cone_Forbidden_Order_0 | counterexample | 307 | counterexample | 307 | 2.0 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_names_a_dropped_new_row.rdra | StateModel_Order | - | - | state model | 307 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_names_a_dropped_new_row.rdra | StateModel_Ticket | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_names_a_dropped_new_row.rdra | StateModel_Voucher | - | - | state model | 289 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_param_on_a_stub.rdra | Cone_Forbidden_Order_0 | counterexample | 1141 | counterexample | 1141 | 2.2 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_param_on_a_stub.rdra | StateModel_Order | - | - | state model | 1141 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_param_on_a_stub.rdra | StateModel_Ticket | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_rise_param_on_a_stub.rdra | StateModel_Voucher | - | - | state model | 197 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_triggered_param_on_a_stub.rdra | Cone_Forbidden_Order_0 | counterexample | 143 | counterexample | 143 | 2.4 |
| crates/rdra-ish-cli/tests/engine_corpus/cone_triggered_param_on_a_stub.rdra | StateModel_Order | - | - | state model | 143 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_triggered_param_on_a_stub.rdra | StateModel_Ticket | - | - | state model | 37 | - |
| crates/rdra-ish-cli/tests/engine_corpus/cone_triggered_param_on_a_stub.rdra | StateModel_Voucher | - | - | state model | 145 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_counted_exposes_lost_run.rdra | Cone_EventOverflow_Order_EvDispatched_Deliver | ok | 13 | ok | 13 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_counted_exposes_lost_run.rdra | Cone_OrderComplete | counterexample | 13 | counterexample | 13 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_counted_exposes_lost_run.rdra | Cone_ParcelComplete | ok | 21 | ok | 21 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_counted_exposes_lost_run.rdra | StateModel_Order | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_counted_exposes_lost_run.rdra | StateModel_Parcel | - | - | state model | 21 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_creating_use_case.rdra | Cone_PendingPays | counterexample | 23 | counterexample | 23 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_creating_use_case.rdra | Cone_BillPays | ok | 8 | ok | 8 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_creating_use_case.rdra | StateModel_Bill | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_creating_use_case.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_enabled_by_leaving_step.rdra | Cone_PaidShips | ok | 73 | ok | 73 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_enabled_by_leaving_step.rdra | StateModel_Order | - | - | state model | 73 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_enabled_disabled_forever.rdra | Cone_PaidShips | counterexample | 43 | counterexample | 43 | 1.5 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_enabled_disabled_forever.rdra | StateModel_Order | - | - | state model | 43 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_same_edge_two_bindings.rdra | Cone_LoopsForever | counterexample | 13 | counterexample | 13 | 1.4 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_same_edge_two_bindings.rdra | StateModel_Order | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_selfloop_not_enabling.rdra | Cone_PaidShips | counterexample | 7 | counterexample | 7 | 1.4 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_selfloop_not_enabling.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_split_use_case.rdra | Cone_Unique_Settlement_Claim | ok | 40 | ok | 40 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_split_use_case.rdra | Cone_Ends | ok | 40 | ok | 40 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_split_use_case.rdra | Cone_EndsUnfairSplit | not decided | 40 | not decided | 40 | 1.8 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_split_use_case.rdra | RdraSpec_EndsUnfairSplit | counterexample | 280 | counterexample | 280 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_split_use_case.rdra | StateModel_Bell | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_split_use_case.rdra | StateModel_Claim | - | - | state model | 40 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_split_use_case.rdra | StateModel_Settlement | - | - | state model | 40 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_stop_vs_wf_next.rdra | Cone_PaidShips | ok | 13 | ok | 13 | 1.5 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_stop_vs_wf_next.rdra | Cone_ShippedReopens | counterexample | 13 | counterexample | 13 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_stop_vs_wf_next.rdra | StateModel_Order | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_triggered_handler.rdra | Cone_PostedFair | ok | 65 | ok | 65 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_triggered_handler.rdra | Cone_PostedUnfair | not decided | 65 | not decided | 65 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_triggered_handler.rdra | RdraSpec_PostedUnfair | counterexample | 455 | counterexample | 455 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/fair_triggered_handler.rdra | StateModel_Bell | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_triggered_handler.rdra | StateModel_Ledger | - | - | state model | 65 | - |
| crates/rdra-ish-cli/tests/engine_corpus/fair_triggered_handler.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_along_key_moves.rdra | Cone_CapturedPaid | counterexample | 225 | counterexample | 225 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_along_key_moves.rdra | StateModel_Order | - | - | state model | 225 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_along_key_moves.rdra | StateModel_Payment | - | - | state model | 43 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_created_later.rdra | Cone_EventuallyDone | ok | 7 | ok | 7 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_created_later.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_deleted_row_owes_goal.rdra | Cone_PendingPays | counterexample | 13 | counterexample | 13 | 1.4 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_deleted_row_owes_goal.rdra | StateModel_Order | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_first_absent_asymmetry.rdra | Cone_RushFinishes | counterexample | 41 | counterexample | 41 | 1.5 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_first_absent_asymmetry.rdra | StateModel_Gate | - | - | state model | 41 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_first_absent_asymmetry.rdra | StateModel_Order | - | - | state model | 41 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_on_base_values.rdra | Cone_HeldReleased | ok | 13 | ok | 13 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_present_both_ok.rdra | Cone_ReviewApproved | ok | 21 | ok | 21 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_present_both_ok.rdra | Cone_ReviewApprovedPresent | ok | 21 | ok | 21 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_present_both_ok.rdra | Cone_EventuallyApproved | ok | 21 | ok | 21 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_present_both_ok.rdra | Cone_EventuallyApprovedPresent | ok | 21 | ok | 21 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_present_both_ok.rdra | StateModel_Doc | - | - | state model | 21 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_present_modifier.rdra | Cone_HeldReleased | ok | 13 | ok | 13 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_goal_present_modifier.rdra | Cone_HeldReleasedPresent | counterexample | 13 | counterexample | 13 | 1.5 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_no_slot_reuse.rdra | Cone_PaidShips | not decided | 13 | not decided | 13 | 1.4 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_no_slot_reuse.rdra | RdraSpec_PaidShips | ok | 91 | ok | 91 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_no_slot_reuse.rdra | StateModel_Order | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/presence_per_entity_slots.rdra --instance-count 1 --instances Loan=3 --instances Room=3 | Cone_Unique_Booking_tag | ok | 6 | ok | 6 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_per_entity_slots.rdra --instance-count 1 --instances Loan=3 --instances Room=3 | Cone_Unique_Loan_tag | counterexample | 5 | counterexample | 5 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_per_entity_slots.rdra --instance-count 1 --instances Loan=3 --instances Room=3 | Cone_Unique_Member_tag | ok | 2 | ok | 2 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/presence_per_entity_slots.rdra --instance-count 1 --instances Loan=3 --instances Room=3 | Cone_Unique_Room_tag | counterexample | 1 | counterexample | 1 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_least_guard.rdra | Cone_Quantifier_Claim_0 | counterexample | 41 | counterexample | 41 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_least_guard.rdra | Cone_Quantifier_Order_1 | ok | 14 | ok | 14 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_least_guard.rdra | StateModel_Claim | - | - | state model | 41 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_least_guard.rdra | StateModel_Order | - | - | state model | 14 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_most_bound.rdra | Cone_Quantifier_Member_0 | ok | 29 | ok | 29 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_most_bound.rdra | Cone_Quantifier_Shelf_1 | ok | 29 | ok | 29 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_most_bound.rdra | StateModel_Copy | - | - | state model | 29 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_at_most_bound.rdra | StateModel_Loan | - | - | state model | 15 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_can_reach_frees_slots.rdra | StateModel_Bill | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_can_reach_frees_slots.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_count_guard_order.rdra | Cone_Forbidden_Shelf_0 | ok | 35 | ok | 35 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_count_guard_order.rdra | StateModel_Shelf | - | - | state model | 35 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_count_per_entity.rdra --instances Loan=4 --instances Shelf=3 | Cone_Quantifier_Member_0 | counterexample | 25 | counterexample | 373 | 1.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_count_per_entity.rdra --instances Loan=4 --instances Shelf=3 | Cone_Quantifier_Shelf_1 | counterexample | 5 | counterexample | 24 | 1.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_count_per_entity.rdra --instances Loan=4 --instances Shelf=3 | StateModel_Loan | - | - | state model | 63 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_counted_once_per_raise.rdra | Cone_Forbidden_Box_0 | ok | 43 | ok | 43 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_counted_once_per_raise.rdra | Cone_Forbidden_Crate_1 | counterexample | 57 | counterexample | 57 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_counted_once_per_raise.rdra | Cone_BoxBothIn | ok | 43 | ok | 43 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_counted_once_per_raise.rdra | StateModel_Box | - | - | state model | 43 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_counted_once_per_raise.rdra | StateModel_Crate | - | - | state model | 57 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_delete_cascade.rdra | Cone_Forbidden_OrderLine_0 | counterexample | 26 | counterexample | 26 | 1.5 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_delete_restrict.rdra | Cone_DanglingKey_OrderLine_Order | ok | 257 | ok | 257 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_delete_restrict.rdra | StateModel_Order | - | - | state model | 797 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_delete_set_null.rdra | Cone_Forbidden_OrderLine_0 | counterexample | 44 | counterexample | 44 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_edge_free_cone.rdra | Cone_Forbidden_Ticket_0 | counterexample | 7 | counterexample | 7 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_edge_free_cone.rdra | Cone_AfterAssert_Deliver_0 | ok | 13 | ok | 13 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_edge_free_cone.rdra | Cone_AfterAssert_Refund_1 | ok | 13 | ok | 13 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_edge_free_cone.rdra | StateModel_Order | - | - | state model | 43 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_edge_free_cone.rdra | StateModel_Ticket | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_event_overflow.rdra | Cone_EventOverflow_Inbox_EvNoted_Read | counterexample | 183 | counterexample | 183 | 1.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_event_overflow.rdra | Cone_EventOverflow_Outbox_EvQueued_Send | ok | 111 | ok | 111 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_event_overflow.rdra | StateModel_Inbox | - | - | state model | 183 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_event_overflow.rdra | StateModel_Outbox | - | - | state model | 111 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_exactly_along.rdra | Cone_Quantifier_Member_0 | ok | 66 | ok | 66 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_exactly_along.rdra | StateModel_Member | - | - | state model | 66 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_max_card_range.rdra | Cone_MaxCard_Copy_Shelf | ok | 29 | ok | 29 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_cross.rdra | Cone_MultiForbidden_Line_0 | counterexample | 11 | counterexample | 11 | 2.4 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_cross.rdra | Cone_MultiForbidden_Line_2 | counterexample | 21 | counterexample | 99 | 1.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_eq.rdra | Cone_Forbidden_Item_0 | ok | 3 | ok | 3 | 1.2 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_eq.rdra | Cone_Forbidden_Item_1 | counterexample | 21 | counterexample | 21 | 1.2 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_eq.rdra | Cone_Forbidden_Item_2 | ok | 3 | ok | 3 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_eq.rdra | Cone_LimNeverMet | ok | 3 | ok | 3 | 1.2 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_eq.rdra | Cone_ABNeverMet | counterexample | 21 | counterexample | 21 | 1.2 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_ne.rdra | Cone_Forbidden_Item_0 | counterexample | 3 | counterexample | 3 | 1.4 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_derived_in.rdra | Cone_Forbidden_Item_0 | counterexample | 7 | counterexample | 7 | 2.6 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_derived_in.rdra | Cone_Forbidden_Item_3 | ok | 7 | ok | 7 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_derived_in.rdra | Cone_Forbidden_Box_6 | ok | 13 | ok | 13 | 1.2 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_derived_in.rdra | Cone_Forbidden_Box_7 | counterexample | 5 | counterexample | 21 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_columns.rdra | Cone_Forbidden_Item_0 | counterexample | 3 | counterexample | 3 | 1.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_columns.rdra | Cone_Forbidden_Item_1 | counterexample | 2 | counterexample | 3 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_columns.rdra | Cone_Forbidden_Item_3 | counterexample | 10 | counterexample | 21 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_columns.rdra | Cone_Forbidden_Item_4 | counterexample | 4 | counterexample | 7 | 1.2 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_literals.rdra | Cone_Forbidden_Item_0 | counterexample | 7 | counterexample | 7 | 3.4 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_literals.rdra | Cone_Forbidden_Item_1 | ok | 3 | ok | 3 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_literals.rdra | Cone_Required_Item_1 | ok | 3 | ok | 3 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_literals.rdra | Cone_Required_Item_2 | ok | 3 | ok | 3 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_null_enum_bool_literals.rdra | Cone_Unique_Tag_color | ok | 3 | ok | 3 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_precedes_latch.rdra | Cone_ShippedAfterPaid | - | - | ok | 31 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_precedes_latch.rdra | Cone_ShippedAfterAudit | - | - | counterexample | 16 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_precedes_latch.rdra | StateModel_Order | - | - | state model | 31 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_across_delete.rdra | Cone_CapturedStays | - | - | ok | 13 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_across_delete.rdra | Cone_AmountKept | - | - | ok | 31 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_across_delete.rdra | Cone_PendingStays | - | - | counterexample | 3 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_across_delete.rdra | StateModel_Payment | - | - | state model | 31 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_frees_slots.rdra | Cone_StaysBeforeD | - | - | not decided | 12 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_frees_slots.rdra | Cone_CKept | - | - | not decided | 12 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_frees_slots.rdra | RdraSpec_StaysBeforeD | - | - | ok | 11 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_frees_slots.rdra | RdraSpec_CKept | - | - | ok | 11 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_stable_frees_slots.rdra | StateModel_Order | - | - | state model | 21 | - |
| crates/rdra-ish-cli/tests/engine_corpus/safety_unique_sets.rdra | Cone_Forbidden_Pass_0 | ok | 3 | ok | 3 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_unique_sets.rdra | Cone_Unique_Badge_color | counterexample | 3 | counterexample | 3 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_unique_sets.rdra | Cone_Unique_Booking_room_id_slot | ok | 5 | ok | 5 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_unique_sets.rdra | Cone_Unique_Enrollment_course_id_student_id | counterexample | 6 | counterexample | 21 | 1.1 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_vacuity.rdra | Cone_DoneOpenCloses | ok | 7 | ok | 7 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_vacuity.rdra | Cone_AlwaysDone | counterexample | 7 | counterexample | 7 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/safety_vacuity.rdra | StateModel_Order | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_arm_reorders.rdra --instances Board=1 | Cone_Forbidden_Job_0 | ok | 10 | ok | 10 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_arm_reorders.rdra --instances Board=1 | StateModel_Job | - | - | state model | 10 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_deleted_row_owner.rdra --instances Mall=1 | Cone_Quantifier_Mall_0 | counterexample | 28 | counterexample | 28 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_deleted_row_owner.rdra --instances Mall=1 | Cone_DanglingKey_Item_Shop | ok | 137 | ok | 137 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_deleted_row_owner.rdra --instances Mall=1 | StateModel_Shop | - | - | state model | 137 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_first_absent.rdra | Cone_Forbidden_Ticket_0 | ok | 21 | ok | 21 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_first_absent.rdra | StateModel_Ticket | - | - | state model | 21 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_identity_pair.rdra | Cone_MultiForbidden_Account_0 | counterexample | 16 | counterexample | 16 | 2.1 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_identity_pair.rdra | Cone_Unique_Balance_Account | ok | 1 | ok | 1 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_identity_pair.rdra | StateModel_Account | - | - | state model | 4 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_lift_compose.rdra --instances Queue=1 | Cone_Quantifier_Queue_0 | counterexample | 13 | counterexample | 13 | 1.5 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_lift_compose.rdra --instances Queue=1 | StateModel_Job | - | - | state model | 13 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_master_ties.rdra | Cone_MultiForbidden_Visit_0 | counterexample | 84 | counterexample | 84 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_master_ties.rdra | StateModel_Visit | - | - | state model | 84 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_owner_coupled.rdra | Cone_MultiForbidden_Order_0 | ok | 147 | ok | 147 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_owner_coupled.rdra | StateModel_Shop | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_per_entity_bounds.rdra --instances Room=3 --instances Booking=2 | Cone_MultiForbidden_Booking_0 | ok | 31 | ok | 31 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_per_entity_bounds.rdra --instances Room=3 --instances Booking=2 | StateModel_Booking | - | - | state model | 31 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_relink_loop.rdra --instances Ticket=1 | Cone_TicketCloses | counterexample | 9 | counterexample | 9 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_relink_loop.rdra --instances Ticket=1 | Cone_TicketClosesFair | counterexample | 9 | counterexample | 9 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_relink_loop.rdra --instances Ticket=1 | StateModel_Ticket | - | - | state model | 9 | - |
| crates/rdra-ish-cli/tests/engine_corpus/sym_self_owned.rdra | Cone_Forbidden_Task_0 | ok | 43 | ok | 43 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/sym_self_owned.rdra | StateModel_Task | - | - | state model | 43 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_cti_true_rule.rdra | Cone_MultiForbidden_Light_0 | ok | 51 | ok | 51 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_cti_true_rule.rdra | StateModel_Door | - | - | state model | 51 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_cti_true_rule.rdra | StateModel_Light | - | - | state model | 51 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_guarded_null_beside_present.rdra --int-range-max 5 --instance-count 1 | Cone_Forbidden_Item_0 | ok | 38 | ok | 38 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_guarded_present_past_the_top.rdra --int-range-max 5 --instance-count 1 | Cone_Forbidden_Item_0 | ok | 8 | ok | 8 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_inductive.rdra | Cone_Forbidden_Order_0 | ok | 31 | ok | 31 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_inductive.rdra | Cone_Forbidden_Order_1 | counterexample | 111 | counterexample | 111 | 2.3 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_inductive.rdra | StateModel_Order | - | - | state model | 111 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_and_now_boundary.rdra | Cone_Forbidden_Item_0 | counterexample | 7 | counterexample | 7 | 1.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_and_now_boundary.rdra | Cone_Forbidden_Coupon_2 | ok | 42 | ok | 42 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_and_now_boundary.rdra | Cone_Forbidden_Coupon_3 | ok | 18 | ok | 18 | 1.0 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_and_now_boundary.rdra | StateModel_Coupon | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_listing_guard.rdra | Cone_Forbidden_Item_0 | ok | 57 | ok | 57 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_listing_guard.rdra | StateModel_Item | - | - | state model | 57 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_listing_past_the_top.rdra --int-range-max 7 | Cone_Forbidden_Item_0 | counterexample | 91 | counterexample | 91 | 1.6 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_int_listing_whole_range.rdra | Cone_Forbidden_Item_0 | ok | 57 | ok | 57 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_lemma.rdra | Cone_MultiForbidden_Light_0 | ok | 51 | ok | 51 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_lemma.rdra | StateModel_Door | - | - | state model | 51 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_lemma.rdra | StateModel_Light | - | - | state model | 51 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_lemma_run_mark.rdra | Cone_MultiForbidden_Light_0 | ok | 240 | ok | 240 | 0.9 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_lemma_run_mark.rdra | StateModel_Door | - | - | state model | 258 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_lemma_run_mark.rdra | StateModel_Light | - | - | state model | 240 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_lemma_run_mark.rdra | StateModel_Sign | - | - | state model | 258 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_count.rdra | Cone_Forbidden_Shelf_0 | ok | 35 | ok | 35 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_count.rdra | StateModel_Shelf | - | - | state model | 35 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists.rdra | Cone_Quantifier_Order_0 | ok | 77 | ok | 77 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists.rdra | StateModel_Order | - | - | state model | 77 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists.rdra | StateModel_Shipment | - | - | state model | 15 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists_global.rdra | Cone_Quantifier_Gate_0 | ok | 61 | ok | 61 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists_global.rdra | StateModel_Gate | - | - | state model | 61 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists_global.rdra | StateModel_Guard | - | - | state model | 61 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_run_mark.rdra | Cone_MultiForbidden_Light_0 | ok | 240 | ok | 240 | 0.8 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_run_mark.rdra | StateModel_Door | - | - | state model | 258 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_run_mark.rdra | StateModel_Light | - | - | state model | 240 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_needs_run_mark.rdra | StateModel_Sign | - | - | state model | 258 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_now_past_the_top.rdra --int-range-max 6 | Cone_Forbidden_Coupon_0 | counterexample | 40 | counterexample | 49 | 1.4 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_now_past_the_top.rdra --int-range-max 6 | StateModel_Coupon | - | - | state model | 7 | - |
| crates/rdra-ish-cli/tests/engine_corpus/z3_two_ok_three_fails.rdra | Cone_Forbidden_Order_0 | ok | 13 | ok | 13 | 0.7 |
| crates/rdra-ish-cli/tests/engine_corpus/z3_two_ok_three_fails.rdra | StateModel_Order | - | - | state model | 13 | - |
