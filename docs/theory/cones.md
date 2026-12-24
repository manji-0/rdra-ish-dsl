# Cones of influence, reductions, and symmetry

<!-- derived-from ./semantics.md -->
<!-- derived-from ./claims.md#a-cones-of-influence-and-reductions -->

This document states, for rows A1 to A31 of the [claims inventory](./claims.md), when a run
on a smaller system decides what `T_β(M)` (D13) would: a cone of influence, a cone reduced by
an independent sub-lifecycle, a run up to slot permutations, and a run at more instances. It
uses the notation of [semantics.md](./semantics.md) and does not redefine it.

This document describes main at `fe4f154c`. In code citations,
paths are relative to `crates/rdra-ish-core/src/lifecycle/`
unless they start with `cli/` (`crates/rdra-ish-cli/`), `emit/` (`crates/rdra-ish-emit/src/`),
`core-root/` (`crates/rdra-ish-core/src/`) or `core/` (`crates/rdra-ish-core/src/lifecycle/`
itself, as in the claims inventory, so `core/tests/reduce.rs` is `tests/reduce.rs` there); `proofs/`, `scripts/` and `samples/` are paths from the repository root. Test marks, such as "(main only)" and
"(release jobs)", are those of the [claims inventory](./claims.md#how-to-read-a-row). Every
statement about behavior is a reading of the code, and every measured number is quoted from
the doc comment or test named beside it. A fault's stated reaction (a warning and a fallback, a
tool error) is a release build's: where the code marks the fault with `shadow_assert!`, a debug
or `shadow` build panics instead.

Each result has four parts: the statement, its hypotheses with the code that establishes
each one, the proof (marked **Proof** when every step is given, **Proof sketch** when a step
is named but not derived), and the evidence that checks it. A step that does not go through,
or a guarantee the code does not give, is named where it arises. The evidence classes and
open gaps of each claim are in the rows of the
[claims inventory, section (a)](./claims.md#a-cones-of-influence-and-reductions).

---

## Notation added here

<!-- derived-from ./semantics.md#notation -->

"The samples, the domain samples and the corpus" in the evidence means the models
`core/tests/reduce.rs::walked_models` walks: the 23 of `core/tests/cone.rs::SAMPLES` (ec-site,
personal-info, `samples/formal-verification-fail/order.rdra` and 20 of `samples/formal-verification`),
the four of `core/tests/reduce.rs::DOMAIN_SAMPLES` (clinic-ops, patent-ops, food-permit-ops, insurance-claim-ops) and
the corpus cases that build. oidc-auth, api-contract, incremental-order, microblog-oidc and the
other files of `samples/formal-verification` are not among them.

`T = T_β(M) = (S, I, →)` throughout, with variables `V` (D2) and actions `A` (D6). Read `T`
as the system the build returns: the theorems here relate a cone to that system, and some
steps use facts about the builder's output. That it is `T_β(M)` of D13 is claim
[I1](./claims.md#0-the-build), which no theorem here needs. For an
action `a`:

- `Rd(a)` is `cone.rs::TransitionSystem::plain_reads`: the existence of each `Existing` and
  `Parent` parameter, every variable a guard reads other than a copy guard and a mark guard,
  every transition source, and `now` for `Tick`.
- `Mk(a)` is `cone.rs::TransitionSystem::mark_reads`: a list of pairs `(μ, R_μ)`, one per
  raised mark `μ` that `a` reads (D11), with `R_μ` the existence of the `Triggered` parameter
  `μ` selects and the other variables its guards read.
- `Cp(a)` is `cone.rs::TransitionSystem::copy_reads`: a list of pairs `(τ, R_τ)`, one per copy
  guard (`GuardWhy::Copy`, the guard of a copy `sets(UC, E.c == F.d)`, D8), with `τ` the
  column it pins in the successor and `R_τ` what it reads.
- `Wr(a)` is `cone.rs::TransitionSystem::action_writes`, the union of `effect_writes` over the
  effects: the existence for `Create`; the existence, every column, and every owner of the
  entity for `Delete`; the variable for `Assign`, `Transition`, `Choose`; `now` for `Tick`.
  `Wr(a)` is syntactic. It over-approximates what a step can change: D8 keeps a deleted row's
  owners, but `Wr` lists them (the over-listing only adds actions to a cone).
- `ex(v)` is `cone.rs::TransitionSystem::existences`: the existence of `v`'s entity, and for an
  owner also the existence of its parent.

`Rd`, `Mk` and `Cp` take each guard's reads from `cone.rs::TransitionSystem::pred_reads`. Three
Kani harnesses in `cone.rs` prove that it covers what `eval` reads: two states, and two
successors, that agree on `pred_reads(e)` give `e` the same value under any binding, for atoms,
`Not`, `And` and `Or` of at most one part, and one quantifier, on a system of 11 state bytes
([engine-agreement.md, Kani harnesses](../engine-agreement.md#kani-harnesses)). That a step
changes only `Wr(a)`, and that what it writes is a function of `Rd(a) ∪ Wr(a)`, has no harness.
Every build checks each write a step makes against the bytes of `Wr(a)`
(`explore/successor.rs::Successor`, the only handle through which `each_successor` can write
the successor), and debug and `shadow` builds also compare each whole step on BFS's move path with them
(`explore/moves.rs::TransitionSystem::step_at_with`, `check_writes`, claim A1); the successors
the closure check and the scan make (`::successors`) are not compared whole, and the `S` part a
reduced cone's rise or class move writes (`reduce/mod.rs::Reduction::write`) is written outside
`Successor` and is neither checked write by write nor compared whole: the open gap of A1.

For `W ⊆ V`, `π_W : S → S|W` projects a state onto `W` (`TransitionSystem::project`), and
`π_W(σ)` applies it to each state of a trace or behavior. Two behaviors are *stutter
equivalent* when they agree after every finite run of repeated states is collapsed to one
state.

`A_W(K) = K ∪ {a ∈ A : Wr(a) ∩ W ≠ ∅}` is the set of actions *taken* by `W` with kept set
`K`.

---

## The cone of a seed

<!-- derived-from ../state-derivation.md#exploration-by-cone-of-influence -->

**Definition 1 (closure).** For a seed `σ ⊆ V` and a kept set `K ⊆ A`, a set `W ⊇ σ` is
*closed* when, with `A_W = A_W(K)`:

- (C1) `Rd(a) ⊆ W` for every `a ∈ A_W`;
- (C2) for every `a ∈ A_W` and `(μ, R_μ) ∈ Mk(a)`: if `exact_W(a, μ)` then `μ ∈ W` and
  `R_μ ⊆ W`, where `exact_W(a, μ)` holds when `a ∈ K`, or `μ` is a counter of a counted edge
  (`is_counted`), or every action `b` with `μ ∈ Wr(b)` is in `A_W`;
- (C3) for every action `a` and `(τ, R_τ) ∈ Cp(a)`: `τ ∈ W ⇒ R_τ ⊆ W`;
- (C4) `ex(v) ⊆ W` for every `v ∈ W`.

`cone(σ, K)` is the least closed set (`cone.rs::TransitionSystem::cone`).

**Lemma 1.** The least closed set exists, and the loop of `TransitionSystem::cone` returns it.

*Proof.* Each condition has the form "if a property of `W` holds, then some variables are in
`W`", and each premise is monotone in `W`: `A_W` grows with `W`, and so `exact_W(a, μ)` grows
with `W`, since its third disjunct quantifies over writers that must be in `A_W`. The loop starts at
`σ` and adds a variable only when some condition requires it for the current set `s`. By
induction on the iterations, every added variable is in every closed `W ⊇ σ`: if `s ⊆ W`
then `A_s ⊆ A_W` and `exact_s ⇒ exact_W`, so every variable a condition requires of `s` is
required of `W` too. The loop stops on a set that violates no condition, since an iteration that finds a violation adds a variable;
one that adds none goes on only after marking a new action taken. `V` and `A` are finite, so it stops,
and its result is a closed set contained in every closed set: the least one. ∎

**The seeds.** Each kind of check builds its seed and kept set differently.

| Target | Seed and kept set | Code |
|---|---|---|
| Entity view `E` | `Exists(E)` and `E`'s columns; `K` = actions with a written (`New` or `Existing`) parameter on `E` | `target_seed`, `Target::Entity` |
| Invariant | binder existences and the body's reads; `K = ∅` | `target_seed`, `Target::Invariant` |
| `after(UC)` | binder existences, the post-condition's reads, and `Wr(a)` of each checked step `a`; `K` = those steps | `target_seed`, `Target::AfterAssert` |
| Property `P` | `property_reads(P)`, and for each fair action `a`: `Wr(a)` and the existence of each `New` parameter's entity; `K` = the fair actions | `property_seed` |
| `can_reach` | the fixed point of `keep_writers(·, true)`: `K` = every action writing into the cone, the seed grown by the existence of each entity such an action creates | `reach_seed`, `keep_writers` |

The function `closed_cone` (`keep_writers(·, false)`) is called only by the TLA+
printer (`emit/tla/module.rs`). The same closure feeds verdicts through
`cone.rs::TransitionSystem::exact_target_cone(target, slots)`, which runs `keep_writers(·, slots)`
from the target's seed with the target's kept actions taking part from the start (so a writer
that only a kept action reads is kept too), and then `cone`. With `slots = false` it decides an entity cone that leaves a mark out
(`target_cone`, [Safety cones](#safety-cones)) and the last round of `recheck_on` when its
caller passes `slots = false`, as `targets.rs` and `cli/src/verify/bfs.rs::recheck_cones` do.
With `slots = true` it is the last round of
`recheck_on(…, true, …)` from `cli/src/verify/escalate.rs::verdict` (under `::escalate`), and
`select.rs::TransitionSystem::select` takes `exact_target_cone(t, true)` to name the entities
the targets of a scoped run read.

**Definition 2 (deviations).** Let `W = cone(σ, K)` and `C = T|W =
restrict_to(W, K)`. `W` has

- a *freed entity* `E` when some `a ∈ A_W` has a `New` parameter on `E` and `Exists(E) ∉ W`
  (`cone.rs::TransitionSystem::cone_frees_slots`);
- a *left-out mark* `μ` when some `a ∈ A_W` has `(μ, R_μ) ∈ Mk(a)` and `μ ∉ W`
  (`cone.rs::TransitionSystem::cone_leaves_marks` decides it for a cone;
  `trace.rs::TransitionSystem::free_triggers` names the use cases a trace runs this way);
- a *dropped copy* when some `a ∈ A_W` has `(τ, R_τ) ∈ Cp(a)` with `τ ∉ W`.

`W` is *exact* when it has no freed entity and no left-out mark. A dropped copy does not
spoil exactness (Lemma 3, case (iv)).

**What `restrict_to` keeps.** `restrict.rs::TransitionSystem::restrict_to_mapped`, with `havoc` on as `restrict_to` calls
it, keeps the actions of `A_W` and drops the rest; for a kept action it keeps the effects that write `W`,
every guard whose reads are in `W` except a copy guard whose target is outside `W` and a guard
that names a dropped parameter other than a freed entity's `New` one, and every parameter except a `New` parameter on an entity whose
existence is outside `W`, a `Triggered` parameter whose mark is outside `W` (its guards go with
it), and a parameter on an entity neither kept nor stubbed. A cone has no stub: by (C4) the
parent of every owner in `W` has its existence in `W`. The renumbering of the parameters
(`restrict.rs::drop_params`, `::renumber_by`) takes it that no kept guard or effect names a
dropped parameter, and panics on one.

**What every run checks of a cone.** `cone_check.rs::TransitionSystem::cone_faults` checks
each cone `target_cone`, `property_cone` and `exact_target_cone` return: `σ ⊆ W`, (C1)–(C4)
recomputed from `plain_reads`, `mark_reads`, `copy_reads`, `action_writes` and `existences`
(closure, not minimality: Lemma 2 needs only that `W` is closed), and, for an entity's cone
and a `can_reach`'s, no left-out mark (and no freed entity for a `can_reach`'s). A fault gives
the cone `V` with the same `K`, which is closed
and exact, with a warning (a debug or `shadow` build panics). An exact cone's exactness is checked by
`vouch.rs::TransitionSystem::certified_exact`: no left-out mark and, with `slots`, no freed
entity; a fault there gives the cone `V` with every action kept, with a warning (a debug or
`shadow` build panics). `cone_check.rs::TransitionSystem::restriction_faults` checks every `restrict_to` against the
paragraph above (`prove/mine.rs::mine` restricts its cones through `restrict_to_mapped` itself, which this check does not meet): the kept actions are `A_W`, each keeps as many effects as it has on `W` and as many guards as
the rule keeps (counts, where the parameters are compared one by one), so that the
only guards and parameters it drops are a copy guard with `τ ∉ W`, a left-out mark's guards
and `Triggered` parameter, and a freed entity's `New` parameter, whose `Create` goes with it.
Under closure every other guard reads `W`, so it stays. A freed entity's row is read by no
guard of `A_W` but a copy guard into it, which goes because its target is outside `W`: a
plain guard that read the row would put its var in `W` by (C1) and the existence by (C4).
A fault there stops the run as a tool error. The cones of `targets.rs::recheck_on`'s rounds before its exact one, the first included, come from `cone` directly, so only the restriction check
meets them.

---

## Projection and lifting

<!-- derived-from ../design/cone-soundness.md#a-propertys-cone-decides-under-its-own-fairness -->

Everything in this section and the next three rests on two lemmas about one step.

**Lemma 2 (projection).** Let `W = cone(σ, K)` and `C = T|W`. Then `π_W(I_T) = I_C`, and for
every step `s →_{a,p} s'` of `T`:

- if `a ∉ A_W` then `π_W(s') = π_W(s)`;
- if `a ∈ A_W` then `π_W(s) →_{a|W, p|W} π_W(s')` is a step of `C`, where `p|W` drops the
  parameters `restrict_to` drops.

Hence `π_W(Reach(T)) ⊆ Reach(C)`, and every trace or behavior of `T` projects, after its
stutter steps are allowed, to one of `C`. No hypothesis is needed.

*Proof.* `I_T` is a product over components of per-component value sets (D4), and
`restrict_to` keeps each kept variable's declaration with its start and base; the projection of
a product onto some of its factors is the product of those factors, so `π_W(I_T) = I_C`.

If `a ∉ A_W`, then `Wr(a) ∩ W = ∅`; every effect writes only variables of `Wr(a)` (D8), so no
component in `W` changes.

If `a ∈ A_W`: (1) Every parameter `a|W` keeps binds the same slot under the same admissibility
rule (D7). `Existing`, `Parent`, and `Triggered` read their entity's existence, which is in `W`
for a kept parameter; `New` takes the lowest absent slot, read from `Exists(E) ∈ W`;
`Earlier` admits any slot and is selected by a `GuardWhy::Run` guard
(`build/actions.rs`), which is an ordinary guard. (2) Every guard of `a|W` is a guard of `a`
whose reads lie in `W`, so it has the same value on `π_W(s)` and `π_W(s')` as on `s` and
`s'`. (3) Every effect of `a|W` is an effect of `a` writing `W`; its new value is a literal, a
parameter's slot, a transition arm applied to the source (`Rd(a) ⊆ W` by (C1)), or `now + 1`
(`now ∈ Rd(a)`). The fork `s'` took of each `Transition` and `Choose` on `W` is a fork of
`a|W`, and every successor guard of `a|W` holds on it by (2). So `π_W(s') ∈ Post_{a|W}(π_W(s),
p|W)`. Induction on the length of a trace gives the rest. ∎

**Lemma 3 (lifting).** Let `W` be exact. For every state `s ∈ S` (reachable or not) and every
step `π_W(s) →_{a|W, p} r'` of `C`, there is a step `s →_{a, p} s'` of `T` with
`π_W(s') = r'`. The action and the parameters are the same.

*Proof.* (i) *No parameter is dropped.* A `New` parameter is dropped only on a freed entity, and a
`Triggered` one only with a left-out mark; `W` has neither. An `Existing` or `Parent` parameter's
existence is in `Rd(a) ⊆ W`; an `Earlier` parameter's entity holds the run mark its `Run`
guard reads, whose existence is in `W` by (C4); a `Triggered` parameter's existence is in
`R_μ ⊆ W` by (C2) with the mark exact. So `p` binds every parameter of `a`, each admissibly in
`s` because admissibility reads only existences in `W`.
(ii) *Every guard of `a` other than a dropped copy guard holds at `s` and in the successor
built below.* A guard that is neither a copy nor a mark guard reads `Rd(a) ⊆ W`; a mark guard
reads `μ` and `R_μ`, in `W` since the mark is exact; a copy guard with `τ ∈ W` reads
`R_τ ⊆ W` by (C3). Each of these guards is a guard of `a|W` and holds on the `W`-part.
(iii) *Effects.* Build `s'` from `s` by applying every effect of `a`. On `W` take the forks
`r'` took. A `Transition` writes a variable it reads, so every `Transition` of `a` is on `W`.
A `Choose` outside `W` takes any listed value, except as in (iv). A step writes no column of a
row it deletes except through the delete, which writes that row's columns their base and makes
no choice of it (`explore/moves.rs`): any other write of such a column is the error
`ConflictingEffects` (`build/actions.rs::Builder::writes_of_deleted_rows`, and
`build/sets.rs::Builder::copy_effects` for a copy). So every other write of a column, every
choice, and every copy target is on a row the step keeps. A step may still write a variable of
a deleted row that is not a column, such as the latch `build/events.rs::raise` sets on each row
of the mark entity (D11); that write makes no choice, and `a|W` makes the same write when it
writes `W`. Then `π_W(s') = r'`.
(iv) *A dropped copy guard.* It reads `τ' = source`, with `τ ∉ W`. The builder writes a copy
target only through a `Choose` over the target's whole domain and rejects a second write of
the same column in the action (`build/sets.rs`, where `build/mod.rs::prior_write` gives `ConflictingEffects`), and
`core-root/analysis/effect.rs::copyable` admits a copy only between columns with the same values and a
nullable source only into a nullable target. So the `Choose` on `τ` has a fork equal to the
source's value the guard reads (in `s` for an updated or earlier row, in `s'` for a row the step
creates, D8), which does not depend on `τ`. Take that fork. Every guard of `a` holds at
`(s, s')`, so `s' ∈ Post_a(s, p)`. The target is on a row the step keeps, by (iii), so the
fork is taken. ∎

**Theorem A1 (exact cones).** If `W = cone(σ, K)` is exact then

1. `Reach(C) = π_W(Reach(T))`;
2. every finite trace of `C` lifts to a finite trace of `T` with the same actions and
   parameters, step for step, and the same projection;
3. every behavior of `C` lifts to a behavior of `T` with the same projection, and every
   behavior of `T` projects to a behavior of `C` (stutter steps allowed).

So for every check `restrict_to` keeps, the verdict on `C` is the verdict on `T`. It keeps a
state rule, a temporal property or a `can_reach` whose reads are in `W`, and an `after`
assertion whose reads are in `W` and whose checked steps are all actions of `A_W`
(`restrict.rs::TransitionSystem::restrict_to_mapped`; with `havoc` off, as in the extended
sub-lifecycle, which checks nothing, it also drops an `after` whose post names a dropped
parameter).

*Proof.* `⊇` of (1) and the second half of (3) are Lemma 2. For `⊆` and (2), induct on a trace
`r₀ … r_k` of `C`: `r₀ ∈ I_C = π_W(I_T)` gives `s₀ ∈ I_T` with `π_W(s₀) = r₀`, and Lemma 3 lifts
each step from the current `s_i`, whatever `s_i` is. The first half of (3) is the same
construction continued forever. For a state rule, an `always`, or `can_reach`'s trigger, the
value at `s` depends on `π_W(s)` only, so a violation exists in one system iff it exists in
the other. For an `after` assertion, the checked step's writes are in the seed, so a step of
`T` changes the state iff its projection does (D17 checks state-changing steps). ∎

*Hypotheses and code.* Exactness: `cone_frees_slots` and `cone_leaves_marks` are false for the
cone. Per trace, `trace.rs::TransitionSystem::annotate` records the freed entities a trace
creates past the bound (`over_bound`) and the left-out marks it runs without
(`free_triggers`), and `trace.rs::Trace::vouched` holds when the second is empty and, for a check that needs
the slots, the first too (Corollary A28′
below). The builder facts of (iii) and (iv): `build/actions.rs::Builder::writes_of_deleted_rows`,
`build/sets.rs` and `core-root/analysis/effect.rs::copyable`.

*Evidence.* P-full (this section). R: the run-time write check and the cone certificate above. M: the `shadow` comparison above. D: `core/tests/cone.rs::cone_exploration_equals_the_projection_of_the_whole_system`
compares the cone's reachable set with the projection of the whole system's. The comparison
(`core/tests/cone.rs::assert_cones_exact`) asserts equality of the reachable set with the
projection only on cones with neither deviation. On a cone that frees slots or leaves a mark
out it asserts the inclusion `π_W(Reach(T)) ⊆ Reach(C)` of Theorem A2, and it asserts that no
entity cone that frees no slots leaves a mark out ([Safety cones](#safety-cones)).
`::a_cone_that_leaves_a_mark_out_keeps_the_whole_systems_verdict_and_view` runs it on a cone
with a left-out mark, so the exactness condition is tested against a cone that has one. U:
`core/tests/cone.rs::a_parent_existence_joins_the_cone_without_its_columns` checks that a
parent's existence joins a child's cone, through the `Parent` parameter the child's creation
reads (C1), without the parent's columns.

---

## Safety cones

<!-- derived-from ../state-derivation.md#exploration-by-cone-of-influence -->
<!-- derived-from ../formal-verification.md#known-verification-gaps -->

**Theorem A2 (over-approximating cones).** For every `W = cone(σ, K)`, exact or not,
`π_W(Reach(T)) ⊆ Reach(C)`. Hence `C ⊨ R ⇒ T ⊨ R` for every state rule and `after` assertion
`R` whose reads are in `W` (for an `after` assertion, the checked steps must be in `K` and
their writes in the seed, as the seeds table gives them).

*Proof.* The inclusion is Lemma 2. A state rule reads `W`, so a violating state `s ∈ Reach(T)`
projects to a violating state `π_W(s) ∈ Reach(C)`. For `after(UC)`, D17 checks only steps that
change the state. Let `s →_{a,p} s'` be a reachable step of `T` with `a` a checked step of `UC`,
`s' ≠ s`, and the post-condition false. The seed holds `Wr(a)` and `a ∈ K ⊆ A_W` (the `after` row
of the seeds table), so the variables the step changes are in `W`, and `π_W(s') ≠ π_W(s)`. By
Lemma 2, `π_W(s) →_{a|W, p|W} π_W(s')` is a step of `C`. It changes the state, and the
post-condition reads `W`, so the step violates the assertion in `C`. A step of `T` outside `A_W`
projects to a stutter, which D17 does not check. ∎

Theorem A2 covers *universal* checks only: a violation in `T` gives a violation in `C`. The
findings of an entity cone are existential or branching. `StateDiag::NoWitness`,
`::NeverRuns`, `::ArmNeverTaken`, and `::ValueNeverChosen` say that no reachable state or edge
has a property. `::Deadlock` says that a reachable state is stuck: no path from it changes the lifecycle column or deletes the row ([semantics.md, D25](./semantics.md#d25)). An over-approximating `C`
reaches more states and edges than `π_W(T)` does, so it can satisfy such a check that `T`
fails, and it can also fail one that `T` satisfies. Those checks need exactness (Theorem A1),
or A8's bisimulation on a reduced cone. No entity cone leaves a mark out
(`cone.rs::TransitionSystem::target_cone`, below); an entity cone can still free slots,
and then its findings are those of the system in which a freed entity never runs out of slots:
what the cone reaches lifts at a larger bound (Proposition A28), and a finding `T_β(M)` has only
because a freed entity has no slot left is not reported (the paragraph on a freed entity, below).

A counterexample of a non-exact cone is a run of `C`. What it says about `T` depends on the
deviation.

**Proposition A28 (freed slots lift at a larger bound).** Let `W` have no left-out mark and let
`F` be its freed entities. Let `ρ` be a trace of `C` that binds `c_E` `New` parameters on each
`E ∈ F`. Then `ρ` lifts, step for step, to a trace of `T_{β'}(M)` with `n'_E = max(n_E, c_E)` for
`E ∈ F` and `n'_E = n_E` otherwise. In particular, when `c_E ≤ n_E` for every `E ∈ F`, it lifts to
`T_β(M)` itself.

*Proof.* No variable of `W` belongs to an entity of `F`, by (C4) and `Exists(E) ∉ W`, so `C` is
the same system at `β` and `β'`. Lift as in Lemma 3, except that a `New` parameter on `E ∈ F` is
bound to the lowest absent slot of `E` in the lifted state. The lifted trace runs only actions
of `A_W`, so `E`'s slots are taken only by these `c_E` bindings; slots are never reused (D7), so
the `j`-th binding finds slot `j - 1` absent whenever `j ≤ n'_E`. No guard of an action in `A_W`
reads `Exists(E)` (it is outside `W` and every non-copy, non-mark guard reads `Rd ⊆ W`), and no
other step of the proof of Lemma 3 reads `F`. ∎

`trace.rs::TransitionSystem::over_bound` lists exactly the `E ∈ F` with `c_E > n_E`, and
`cli/src/state_findings.rs` prints `note: … creates more E instances than the instance bound
allows`. So a safety counterexample with empty `free_triggers` and an empty `over_bound` is a
reachable violation of `T_β(M)`, and one with empty `free_triggers` and a non-empty
`over_bound` is one of `T_{β'}(M)` (Corollary A28′).

*Evidence.* P-full (this section). U:
`core/tests/trace.rs::a_trace_that_takes_more_slots_than_a_freed_cone_counts_is_marked` (a
forbidden's cone that does not count Payment's slots finds a trace that creates a second
Payment at one instance, and its `over_bound` is `["Payment"]`), and
`core/tests/cone.rs::an_entity_the_view_does_not_read_never_runs_out_of_slots` (on
`samples/personal-info` at one instance, the card and address views reach the states of use
cases that also create an `AuditLog` the views do not read). Neither test lifts a trace to
`T_{β'}(M)`; the lift is the proof's.

**Corollary A28′ (exactness per trace).** Let `ρ` be a trace of `C = T|W` none of whose steps
runs an action that reads a mark outside `W` (`free_triggers` of `ρ` is empty). Then `ρ` lifts,
step for step, as in Proposition A28, whether or not `W` has a left-out mark elsewhere.

*Proof sketch.* The proofs of Lemma 3 and Proposition A28 use exactness one step at a time:
case (i) needs that the step's own action has no dropped `Triggered` parameter, and case (ii)
that its own mark guards read marks in `W` together with what they read. Let the step's action
`a ∈ A_W` read a mark `μ ∈ W`. Every writer `b` of `μ` has `Wr(b) ∩ W ≠ ∅`, so `b ∈ A_W`, so
`exact_W(a, μ)` holds by its third disjunct, and (C2) gives `R_μ ⊆ W`. So `restrict_to` keeps
the `Triggered` parameter and the mark guards of `a`, and Lemma 3's cases (i) and (ii) go
through for that step. No step of `ρ` runs an action that reads a mark outside `W`. ∎ That `free_triggers` lists every step whose
action reads a mark outside the cone (`trace.rs`) is the one fact the corollary takes from the
code. Every build checks it on each counterexample (`vouch.rs::free_trigger_faults`): the
marks each step's action reads are read again off its guards (`pred_reads`), without
`mark_reads`, and a trace whose two lists differ lists both, so it stays a candidate.

**Left-out marks: candidates and refinement.** A cone leaves `μ` out when the handler is not kept, `μ`
is no counter, and some writer of `μ` is not taken (Definition 1, (C2)); then `restrict_to` drops the handler's guard on `μ` and its `Triggered`
parameter, and `C` runs the handler without the event. Nothing bounds the bound at which `T`
would allow it: the event order (D11) can forbid the run at every `β`. A counterexample that
runs such a handler is a candidate only. The code decides every candidate again before it
counts, as counterexample-guided refinement does (Clarke et al. 2000):

- `targets.rs::TransitionSystem::recheck_on` decides a state rule or an `after` assertion by
  rounds. Each round runs the current cone, reduced as `verify` reduces one. A counterexample
  the cone vouches for (`Trace::vouched`: no `free_triggers`, and with `slots` no `over_bound`)
  is the verdict, a lifted trace by Corollary A28′. Otherwise `TransitionSystem::refine` adds
  to the kept actions every action that raises an event the trace ran without, and to the
  seed the existence of each entity the trace created past the bound, and the next
  round runs. A round that names nothing new runs the exact cone
  (`cone.rs::TransitionSystem::exact_target_cone`: `keep_writers` to its fixed point, so no
  mark is left out and, with `slots`, no slot is freed). A round without a counterexample
  decides the check: it holds when the run ended, and is undecided when a cap or the memory
  limit stopped it.
  The loop ends because each round keeps more actions or reads more variables, and both sets
  are finite. That the exact cone's counterexample is vouched for follows from
  `exact_target_cone`, and every build checks both: the exact cone reads every mark and,
  with `slots`, counts every slot, or the whole system stands for it; and a counterexample of
  the exact cone that is not vouched for is `Recheck::Fault`, a tool error for its check
  (`vouch.rs::certified_exact`, `::unvouched_fault`).
- `verify` (`cli/src/verify/bfs.rs::recheck_cones`, called before the prover reads the safety
  verdicts) and `check` (`targets.rs`, the verdict of an invariant or `after` target) recheck,
  without `slots`, each violation whose trace has a free trigger; only the vouched violations
  and the rechecked ones count (`BfsCone::violations`), so `cli/src/verify/refuted.rs::refuted` and the
  run's result read no candidate. A freed-slot counterexample without a free trigger still
  prints, with its `over_bound` note, as Proposition A28 allows, and `cli/src/verify/refuted.rs::instances`
  raises the count of each entity in `over_bound` to the rows the trace creates of it, keeping
  every other entity's count.
- `cli/src/verify/escalate.rs::escalate` rechecks with `slots`, so a counterexample it prints is a run of
  `T_{β+k}(M)` itself, and it prints the instances of the cone that found it.
- A property cone with a left-out mark counts only its `ok`: `cli/src/property_cone.rs::inexact` gives
  `Why::LeavesMarks` (after `Why::FreesSlots`), so a counterexample there is `not decided` on
  the cone and runs on the whole model, and `explore/properties.rs::TransitionSystem::decide_property`
  decides an explored form's violation again on `T` when `cone_frees_slots` or
  `cone_leaves_marks` holds.

The recheck guards the counterexamples only. For a universal check a candidate cannot yield a
wrong `ok`: a state rule, an `after` assertion, or a property passes on `C` only if it passes
on `T` (Theorems A2 and A4.1). What the recheck prevents is a candidate printed or counted as a
counterexample, and an `at k instances` that understates the bound a freed-slot
counterexample needs. Evidence:
`core/tests/trace.rs::a_candidate_counterexample_refines_its_cone_with_the_events_raisers`
(the refined cone adds the raiser, finds the vouched trace, and lies inside the exact one;
the test asserts neither the number of rounds nor that the cone is strictly smaller),
`::a_recheck_that_counts_every_slot_finds_only_runs_within_the_bound`, and
`core/tests/cone.rs::a_cone_that_leaves_a_mark_out_keeps_the_whole_systems_verdict_and_view`.

**Entity-cone findings are read on cones exact for marks.** For the existential and branching
findings of an entity cone, a left-out mark would produce a wrong `ok`.
`targets.rs::entity_findings` and `findings.rs::state_model_findings` decide `NoWitness`,
`Deadlock`, `NeverRuns`, arms never taken, and values never chosen on the entity's cone
(formal-verification.md, "State models with TLC alone", names the deadlocks and the states
with no witness), and neither reads a trace's
`free_triggers`. A left-out mark lets `C` run a handler that `T` holds back, and that adds
edges and states. An added edge can leave a state that is a deadlock of `T`. An added state can
witness a lifecycle state that `T` never reaches, or run a use case that never runs in `T`. In
each case the finding is missing, and a missing finding has no trace for a per-trace check to
read. `NeverRuns`, arms, and values are combined over every entity cone that keeps the action
(`targets.rs::RunsSoFar`), and one cone that fires the action clears the finding, so a single
cone with a left-out mark would hide the finding for the whole run.

So the cone is made exact for marks instead of checking traces:
`cone.rs::TransitionSystem::target_cone` returns `exact_target_cone(target, false)` for an
entity whose own cone would leave a mark out, so every cone that feeds the state-model findings
and `RunsSoFar` has no left-out mark, and Theorem A1 or A8 applies to it when it frees no
slot (the paragraph on a freed entity, below, says what one that frees slots reads). `core/tests/cone.rs::assert_cones_exact` asserts that no entity cone that frees no slots
leaves a mark out, on every sample it runs; `target_cone` makes every entity cone exact for
marks, freed slots or not. A model of a handler the cone takes while its raiser
starts from a state never reached is the engine-corpus case
`cli/tests/engine_corpus/cone_entity_mark_left_out.rdra`, whose `expect` lines hold both
engines to Order's deadlock at `placed` and the missing witness of `shipped`.
`core/tests/cone.rs::a_cone_that_leaves_a_mark_out_keeps_the_whole_systems_verdict_and_view`
is a smaller model of the same shape (Doc, Note, `Review` raising the event `Finalize`
handles, and `Close` reading `Doc.status == final`): it asserts that Note's own cone leaves
the mark out, that `target_cone` gives Note a cone that does not, and runs
`assert_cones_exact` on the model.

A freed entity gives a weaker version of the problem, which remains: the cone's findings are
those of the system in which the freed entity never runs out of slots (the bounds line of a run
says `entities a check does not read are unbounded`). What the cone reaches lifts at a larger
bound (Proposition A28), so a missing witness or a use case that never runs, which `T_β(M)` has
at `β` only because a freed entity has no slot left, is not reported. Neither is a deadlock
that only the bound on a freed entity causes (the warning `deadlock at the bound`), which
`T_β(M)` can have at every `β` (as when a use case outside the cone can take the entity's
last slot at any bound). So the result differs from `T_β(M)`'s by what the bound on a freed
entity blocks, not by the event order.

**Proposition A3 (counters are never left out).** If `W` holds the counter `κ` of a counted
edge `triggers(Ev, UC).counted(k)`, then every raiser and the handler of that edge are in
`A_W`, and every mark guard on `κ` of an action in `A_W` is exact.

*Proof.* The raisers and the handler write `κ` (D11: a raise moves `i` to `i+1`, the handler
moves `i` to `i-1`), so they are in `A_W` once `κ ∈ W`. A mark guard on `κ` is exact by the
`is_counted` disjunct of (C2). ∎

The claim's second half says that a cone that holds a raiser holds the handler. By
Proposition A3 it is enough that such a cone holds the counter. This needs a raise to read `κ`. `build/events.rs::count_up` builds the raise as an `Effect::Transition { var:
κ, … }` on the last action of the raiser. Its arms `0..=k` map `i` to `i+1`, and no arm leaves
`over`. `count_down` builds the handler's decrement as a `Transition` on `κ` on its first action
in the same way. A `Transition`'s source is in `plain_reads` (Notation: "every transition
source"), so `κ ∈ Rd(a)` for the raising action and for the handler. Once either action is in
`A_W`, (C1) brings `κ` into `W`. `count_up` returns early when the raiser's last action has no
parameter on the entity, but that case does not arise. `build/events.rs::edge` takes the
entities whose marks the handler reads (`reads`) from `common`, the entities that every
raiser's last action binds. `countable` rejects a raiser that binds two rows of such an entity.
So `count_up` always adds the effect. `count_down` also adds a `Transition` on `κ` for every
`GuardWhy::Raised` guard that `read_mark` puts on `κ`. So an action that reads the counter's
mark has `κ ∈ Rd(a)`, and no counter can be left out, even without the `is_counted` disjunct
of (C2). Both halves are proved.

*Evidence.* P-full (by reading `count_up`, `count_down`, and `plain_reads`); R: every split a reduction uses is checked to keep each counted mark in `T` and out of the inputs, and every action that writes one, its raisers and its handler, in `T_a` (`reduce/lemma5.rs::split_faults`, `Clause::Counter`), or the cone is decided unreduced; U: `core/tests/reduce.rs::a_counted_mark_keeps_its_raiser_and_handler_out_of_the_sub_lifecycle`, which checks the reduction's split of an entity's cone (the counter, its raiser and its handler stay in `T`), not the cone: that a cone holding `κ` holds every raiser and the handler, and that a mark guard on `κ` is exact, rest on the reading above.

**Proposition A27 (covered cones).** `ok (checked in Cone_X)` (D23) is printed for a safety cone
`C_s = T|W_s` when `cli/src/verify/tlc.rs::Covered::covers` holds against a cone `C_ℓ = T|W_ℓ` that
passed: the checks of `C_s` are among those of `C_ℓ`, `W_s ⊆ W_ℓ`, `K_s ⊆ K_ℓ`, and every action
of `C_s` keeps, in `C_ℓ`, as many guards and parameters as in `C_s` (the `steps` field of
`cli/src/verify/jobs.rs::ConeSystem`). Then
`T ⊨ R` for every check `R` of `C_s`.

*Proof.* `Covered::covers` requires every check of `C_s` to be among the checks of `C_ℓ`'s module,
and `C_ℓ` passed. So `C_ℓ ⊨ R` for each such `R`, and `T ⊨ R` follows from Theorem A2 applied to
`C_ℓ`. For an `after` check, the inclusions `K_s ⊆ K_ℓ` and `W_s ⊆ W_ℓ` keep its checked steps
in `K_ℓ` and their writes in `W_ℓ`, as A2 requires. `cli/src/verify/jobs.rs::cone_jobs` merges the
kept sets of the targets that share `W_ℓ` into one `K_ℓ`. Lemma 2, which A2 rests on, uses only
(C1) and (C4) for the actions of `A_{W_ℓ}(K_ℓ)`. `A_W(K ∪ K') = A_W(K) ∪ A_W(K')`, so these hold
for the merged set. ∎

The step-shape condition is not needed for the verdict. It is what makes `covers`' own
argument hold, `Reach(C_s) ⊆ π_{W_s}(Reach(C_ℓ))`. The `steps` field of `ConeSystem` maps each action of
`restrict_to(W, K)` to the pair `(guards.len(), params.len())`. The guards and parameters
`restrict_to` keeps are monotone in `W` (What `restrict_to` keeps), so `W_s ⊆ W_ℓ` makes the
sets `C_s` keeps subsets of those `C_ℓ` keeps. Equal counts therefore mean equal sets. No guard
that `C_ℓ` keeps for such an action is a copy guard with a target outside `W_s`, so the
dropped-copy case does not arise.

*Evidence.* P-full relative to the covering cone's `ok`, because the proof reduces to Theorem
A2. `cone_jobs` reduces `C_ℓ` (`reduced_cone_in`), and when it is reduced its `ok` rests on
Theorem A8, as every reduced cone's verdict does: proved for a flat reduction relative to its
hypotheses, and sketched for a nested one or one run up to `H`. Under `--havoc-split` a
covering cone its havoc systems decide passes with no run of `C_ℓ`, and its `ok` then rests on
Theorem A29. U: `cli/tests/verify_cli.rs::a_cone_another_cone_covers_runs_only_when_that_cone_fails`.

---

## Property cones and fairness

<!-- derived-from ../design/cone-soundness.md#a-propertys-cone-decides-under-its-own-fairness -->
<!-- derived-from ../formal-verification.md#temporal-properties-on-a-cone -->

Let `P` be a property with fair actions `Φ` (D20) and `W = cone(property_seed(P))`, so `K = Φ`
and `Wr(a) ⊆ W` and the existence of each `New` entity of `a` is in `W` for every `a ∈ Φ`.

**Lemma 4 (fair instances are decided on the cone).** For every `a ∈ Φ`, every instance `(a, κ)`,
and every `s ∈ S`: `(a, κ)` is enabled at `s` in `T` iff `(a|W, κ)` is enabled at `π_W(s)` in
`C`; and a step of `a` changes `s` iff it changes `π_W(s)`.

*Proof.* `a` has no dropped parameter (its `New` entities are seeded, its marks are exact because
`a ∈ K`, its other parameters' existences are read) and no dropped guard (a copy target is in
`Wr(a) ⊆ W`). So Lemma 3's argument applies to `a` alone, from any `s`, whether or not `W` is
exact elsewhere: a successor of `π_W(s)` under `a|W` lifts to one of `s` under `a`, and Lemma 2
gives the converse. `Wr(a) ⊆ W` gives the second part. ∎

**Theorem A4 (property cones).**

1. (`ok`, no hypothesis beyond the seed.) If `C ⊨ P` under `Plain` then `T ⊨ P` under `Plain`,
   hence under `WfNext` (D21).
2. (Counterexamples, `W` exact.) If `C ⊭ P` under `Plain`, then `T ⊭ P` under `Plain`.

*Proof.* (1) Let `σ` be a behavior of `T` satisfying `Fair_P` that violates `P` at binding `b`.
By Lemma 2, `π_W(σ)` is a behavior of `C` (non-`A_W` steps become stutters). It satisfies
`Fair_P`: if `(a, κ)` is enabled at every state of `π_W(σ)` from some point, it is enabled at every
state of `σ` from there by Lemma 4, so `σ` takes it infinitely often, and each such step is a
step of `a|W` that changes the projection (Lemma 4). The trigger, cause, and goal read
`property_reads(P) ⊆ W`, so `π_W(σ)` violates `P` at `b`.

(2) Lift a violating `Plain` behavior of `C` step by step with Lemma 3; the lift keeps every action
label, so a fair step stays the fair step. A behavior that stops at `r` lifts to one that stops
at the lifted `s`; under `Plain` a stop is allowed iff no fair instance is enabled, which Lemma 4
transfers. For `always`, a violating finite prefix suffices: a finite system with finitely many
weakly fair action instances has, from every state, an infinite behavior that satisfies all of
them and `WF_vars(Next)` (schedule the enabled instances round-robin; machine closure of weak
fairness, Abadi and Lamport 1991), so the prefix extends to a behavior satisfying both. ∎

The second part needs exactness only for the non-fair actions of `A_W`: Lemma 4 makes the fair ones
exact by construction.

**Theorem A5 (the runs of one property).** For `eventually` and `leads_to`, with `whole` meaning
`cone_keeps_every_write(W)` (every `Wr(a) ⊆ W`):

1. `Cone_P` (`Plain`) `ok` ⇒ `T ⊨ P` under `WfNext`. The run reads the *reduced* cone `R`, not
   `C`. `cli/src/property_cone.rs::PropertyCone::bundle` prints `ConeRun::Plain` from `self.reduced`.
   `cli/src/verify/native.rs::native_property` runs `p.cone.reduced`, and `Plain::of` asserts
   (`shadow_assert!`) that its run is of `cone.reduced`. So the implication is Theorem A8.4
   (`R ⊨ P ⇔ C ⊨ P` under `Plain`), then Theorem A4.1, then D21. A8 is proved for a flat
   reduction relative to its hypotheses ((B1)–(B3), which every build certifies on the
   partition the explicit route gives it, and A30 argues on the symbolic route's, and Lemma 6, from the fields of `Lemma6Hyp`), and sketched for a nested
   one or one run up to `H`. When nothing reduces, `reduced` is `C` itself and A4.1 alone suffices.
2. `Cone_P_WF` (`WfNext` on `C`) counterexample, `W` exact ⇒ `T ⊭ P` under `WfNext`.
3. `Cone_P_WF` `ok` and `whole` ⇒ `T ⊨ P` under `WfNext`. On a reduced cone, the native checker's
   first `WfNext` run reads `R` (`decide_liveness_reduced`), and its `ok` is `C`'s by Theorem A15,
   which assumes A8's hypotheses. Otherwise, and in TLC's `WfNext` run, the run reads `C`
   (`cli/src/verify/native.rs::native_property_after`).

*Proof.* (2) Lift the prefix with Lemma 3. If the lasso's cycle changes `C`'s state infinitely often,
its lift changes `T`'s, so `WF_vars(Next)` holds on `T`, and `Fair_P` transfers as in A4.2. If the
behavior stops at `r`, no step of `C` leaves `r`. From the lifted `s`, extend by any maximal path
of `T` steps that leave `π_W` at `r`: a step from a state `s''` with `π_W(s'') = r` that changed
`π_W` would project (Lemma 2) to a step of `C` leaving `r`. The path either ends at a state with no
successor other than itself or, `T` being finite, can be continued forever through a cycle; in
both cases `WF_vars(Next)` holds. Every fair instance is disabled at `r`, so at every state of the
extension (Lemma 4), and the goal reads `W` and stays false.
(3) `whole` puts every written variable in `W`, so every action with an effect is in `A_W`; an
action with none never changes the state. Every writer of a mark is then in `A_W`, so every mark is exact; and
every created entity's existence is in `Wr ⊆ W`. So `W` is exact and every step of `T` that changes
the state changes `π_W`. Then `WF_vars(Next)` of `T` projects to `WF_vars(Next)` of `C`, and
the proof of A4.1 goes through under `WfNext`. ∎

`cli/src/property_cone.rs::after_plain` and `::after_wf` implement exactly these implications, with
"`W` exact" read as `cli/src/property_cone.rs::inexact` being `None` (neither `cone_frees_slots` nor
`cone_leaves_marks`); the `debug_assert!(!whole || inexact.is_none())` in `PropertyCone::under`
is the second sentence of (3).
When neither run decides, `RdraSpec_P` runs on `T`, or the verdict is `not decided`.

**Proposition A6.** On a cone with a freed entity or a left-out mark, `cli/src/property_cone.rs::counterexample`
maps every counterexample to `Undecided(why)`, with `why` the `Why::FreesSlots` or `Why::LeavesMarks`
that `inexact` gives, and `explore/properties.rs::decide_property` runs the explored forms (`stable`,
`unchanged`, `precedes`, and `always`) again on `T` after a violation. Its `always` arm runs only from
tests: its one caller in the CLI, `cli/src/verify/bfs.rs::explored_properties`, passes only the forms
`LtlKind::is_explored` names, and `verify` decides an `always` on its reduced property cone through
`cli/src/verify/native.rs::Answer::of`, or `always_up_to_symmetry` on a run up to symmetry, where an inexact cone's counterexample is `Undecided(why)` (`after_plain`) and
`RdraSpec_P` runs on `T` (A5). Only `ok` is taken from such a cone. The argument depends on the form:

- `stable`, `unchanged`, and `precedes` read the unreduced cone, so their `ok` is sound by
  Theorems A4.1 and A2. Both engines run them there. `cli/src/verify/jobs.rs` builds their explored
  jobs on `restrict_to(cone)` (`LtlKind::is_explored`). `cli/src/verify/bfs.rs::explored_properties`
  calls `decide_property`, which also uses `restrict_to` for every form except `always`.
- `always` reads the reduced cone (`decide_property` calls `reduced_cone` for `Ltl::Always`). So
  do `eventually`, `leads_to`, and `always` in `verify`, through the `Plain` run of A5.1. For
  these forms the `ok` is sound by Theorem A8 (points 1 and 4), then A4.1 and A2. A8 assumes
  (B1)–(B3), certified at run time on the explicit route's partition and argued on the
  symbolic route's (A30), and Lemma 6; it is proved for a flat reduction and
  sketched for a nested one or one run up to `H`.

*Evidence for A4 to A6.* Theorem A4, a statement about the unreduced cone `C`: P-full, given
Lemmas 2 to 4. A5.1, A6, and A5.3 on a reduced cone: the printed verdict is read on the reduced cone and
rests on Theorems A8 and A15, so P-full for a flat reduction, relative to their hypotheses, and
P-sketch for a nested one or one run up to `H`.
A5.2: P-full. D:
`cli/tests/engine_equivalence.rs::a_property_cone_decides_what_the_whole_model_decides` (release jobs, with TLC); corpus rules 1
to 3 (`cli/tests/engine_corpus.rs`). U: `core/tests/explored.rs::a_cone_that_frees_slots_decides_a_violation_on_the_whole_model`;
the unit tests in `cli/src/property_cone.rs`.

---

## `can_reach` cones

<!-- derived-from ../formal-verification.md#recoverability-on-a-cone -->

**Theorem A7.** Let `W` be the cone of `reach_seed(i)`. Then `W` is exact, and for every
`s ∈ Reach(T)` and binding `b`, the formula of D22 holds at `s` in `T` iff it holds at `π_W(s)`
in `C`. A `can_reach` cone is never reduced.

*Proof.* At the fixed point of `keep_writers(seed, true)`, every action writing into `W` is in
`K`, so `A_W = K`; every mark of an action in `K` is exact by (C2); and the seed holds the
existence of every entity an action of `K` creates. So `W` has no left-out mark and no freed
entity. Given `s ∈ Reach(T)`, a path `π_W(s) = t₀ → … → t_r` of `C` with `pres_b` along it and
`g_b(t_r)` lifts by Lemma 3 to a path of `T` from `s` with the same projections, and `pres_b`,
`g_b` read `W`. Conversely a witnessing path of `T` projects (Lemma 2), after its stutter steps are
removed, to one of `C` with the same values of `pres_b` and `g_b` at the retained states, and its
last state is retained. The trigger reads `W`. Theorem A1.1 matches the reachable states. A
reduced cone keeps no `can_reach`: `reduce/mod.rs::TransitionSystem::drop_unreadable_checks`
clears them (its comment: the reduction "says nothing of `AG EF`"). Whether Theorem A8 would
in fact preserve D22's `E[pres U (pres ∧ g)]` is not needed, since no reduced run decides one. ∎

*Evidence.* P-full. D: `core/tests/reach.rs::the_cone_decides_what_the_whole_system_decides`; U:
the other tests of `core/tests/reach.rs`.

---

## The reduction by an independent sub-lifecycle

<!-- derived-from ../design/cone-soundness.md#the-reduction-by-an-independent-sub-lifecycle -->
<!-- derived-from ../formal-verification.md#reduction-by-an-independent-sub-lifecycle -->
<!-- derived-from ../design/event-order.md -->

Let `C` be a cone system (`TransitionSystem::cone_system`) and `seeds` the seeds and kept sets of
the targets sharing it. `reduce/mod.rs::TransitionSystem::reduced_with` builds the reduction.

**Definition 3 (split).** `reduce/split.rs::TransitionSystem::split_with` chooses, among the
anchors (each variable the seeds read), the split with the fewest `T`-variables. For one anchor,
`split_at` computes the least set `T_v` of variables and `T_a` of actions such that the anchor and
every counter are in `T_v`; an action that is kept, writes `T_v`, or writes something and reads a non-monotone variable
of `T_v` is in `T_a` and has `Wr ⊆ T_v`; and a variable and its entity's existence share a side.
Here `Rd` includes the mark reads and the copy reads. Then `S_v = V_C ∖ T_v`, `S_a` the writing
actions outside `T_a`, and:

- `obs = (⋃_{a ∈ T_a} Rd(a) ∪ ⋃ seeds) ∩ S_v`;
- `inputs`: the `T_v` variables an `S_a` action reads raw, with their existences;
- `folds`: the `S_a` actions whose reads of `T` fold into one bit per slot of a key
  (`reduce/fold.rs`, `FoldKey::Param` and `FoldKey::Linked`).

*Monotone* is `reduce/split.rs::TransitionSystem::monotone_vars`: the write edges of the variable, as
pairs of values over all effects of `C`, form no cycle other than self-loops, and the variable is
not a counter and not a column or owner of a deleted entity.

**Lemma 5 (split).** (a) Every `S_a` action writes only `S_v`. (b) Every `T_a` action writes only
`T_v` and reads `S_v` only in `obs`. (c) Every read of an `S_a` action is in `S_v`, `inputs`, or a
fold. (d) Every input is monotone. (e) Every seed's read of `S_v` is in `obs`, and every kept action
is in `T_a`.

*Hypotheses.* The proof reads `split_at`'s result as a pair `(T_v, T_a)` closed under the
conditions of Definition 3 (`Split.lean::Closed`): the anchor and the counters are in `T_v`; an
action that writes something or is kept, and that is kept, writes `T_v`, or reads a
non-monotone variable of `T_v`, is in `T_a`; every variable a `T_a` action writes is in `T_v`;
a variable is in `T_v` iff its entity's existence is. It also takes three facts of the folds
and of `raw_reads` (`Split.lean::FoldData`):

- `raw_rd`: an action's raw reads are among its `Rd`;
- `cover`: every `T_v` read of an `S_a` action is a raw read, the existence of a raw `T_v` read
  (a `Triggered` row, whose existence `existences` of its mark brings back), or a read its fold
  takes;
- `ex_mono`: the existence of a monotone variable is monotone.

*Proof.* Each part is one closure condition or definition (`Split.lean::lemma5_of_closed`).

- (a) Let `a ∈ S_a` write `v`. If `v ∈ T_v`, then `a` writes something and writes `T_v`, so the
  closure puts `a` in `T_a`, which `S_a` excludes. So `v ∈ S_v` (`s_writes_s`).
- (b) A `T_a` action writes only `T_v` by the closure. A read of it in `S_v` is in `obs` by the
  definition of `obs`.
- (c) Let `a ∈ S_a` read `v ∈ T_v`. By `cover`, `v` is a raw read of `a`, and so an input; or
  the existence of a raw `T_v` read of `a`, which `inputs` holds with its existences; or a read
  of `a`'s fold.
- (d) Let `u` be a raw `T_v` read of some `a ∈ S_a`. Then `u ∈ Rd(a)` (`raw_rd`). If `u` were
  not monotone, `a` would write something and read a non-monotone variable of `T_v`, so the
  closure would put it in `T_a`. So `u` is monotone. An input is such a `u` or an existence of
  one, which `ex_mono` makes monotone.
- (e) A seed's read in `S_v` is in `obs` by the definition of `obs`. A kept action is in `T_a`
  by the closure.

`obs ⊆ S_v` and `inputs ⊆ T_v` hold by definition. ∎

`split_at` returns such a closed pair. One pass applies every condition at once, and passes
from the anchor and the counters reach a pair that a pass leaves unchanged, which is closed
and is the least closed pair (`Split.lean::computed_iff`). `split_at`'s in-place loop applies
the conditions one insert at a time, in some order. A closed pair whose members all follow
from the conditions is that least pair, whatever the order (`Split.lean::mem_eq_of_sound`).
That each insert of the loop applies one condition is read from the code. The run-time certificate
below checks (c) and (d) on the split directly, so a split that reaches the reduction meets them whether or not the facts hold.

*Run-time certificate.* Every build checks (a)–(e) and the side rule of Definition 3 on the
split before the reduction uses it (`reduce/lemma5.rs::split_faults`, called by `reduced_with`).
The check reads the split's sets and the seeds, and computes from each action its `Rd` (mark reads
and copy reads included) and `Wr`, and monotonicity with `monotone_vars`, whose topological order
of each input's write graph it holds as a witness (A10); it takes nothing from `split_at`. It also checks that the sets are a split: `T_v` and `S_v` partition `V_C`, each
writing action is in exactly one of `T_a` and `S_a` and no other action is in `S_a`, `inputs ⊆
T_v`, `obs ⊆ S_v`, and each fold is of an `S_a` action. For (c), a variable an `S_a` action reads
outside `S_v` and the inputs is one its fold reads (`Fold::reads`), and each `T_v` variable it reads
outside the fold (`raw_reads`) is an input. On a fault `reduced_with` reduces nothing, so the cone
is decided unreduced, with a warning; a debug or `shadow` build panics. So (a)–(e) hold of every
split a reduction uses, nested ones included, whatever `split_at` computed. What the check does not
show is that `action_reads`, `copy_reads` and `action_writes` are the reads and writes of the step
relation, and that `monotone_vars` is sound (A10), which the order witness of (d) and the
check of each explored rise (A10's run-time certificate) cover in part.

*Evidence.* P-full relative to the closure of `split_at`'s result and the three facts of the
folds (the proof above); R: the certificate above. M: `proofs/lean/RdraIsh/Split.lean` proves the lemma in Lean over an action-level
model of `C` (`Actions.lean`: variables with their entities' existences, valuations, actions
with `Rd`, `Wr`, guard conjuncts and an effect). Definition 3 for one anchor is the least set
`Mem` closed under its conditions, with `split_at`'s skip of an action that writes nothing and
is not kept. A pass of all conditions at once, repeated `|V| + |A| + 1` times, computes it
(`computed_iff`), and any closed pair whose members the conditions derive, in whatever order,
is that least set (`mem_eq_of_sound`). Lemma 5 (a)–(e) holds of every closed pair, with `obs`
and `inputs` as defined above (`lemma5_of_closed`), so of the split of every anchor and of the
one `split_with` picks. (d) follows from
the closure, `raw_reads ⊆ Rd`, and the hypothesis that an existence of a monotone variable is
monotone (`FoldData.ex_mono`); `monotone_vars` itself is a parameter, modelled on its own in
`proofs/lean/RdraIsh/Monotone.lean`, where an existence that only creates and deletes write, and
that is no counter and no column or owner of a deleted entity, is monotone
(`Monotone.lean::existence_monotone`). With the locality of `Rd`
and `Wr` (`Actions.lean::Local`: a guard conjunct depends only on `Rd ∪ Wr`, an effect changes only `Wr`,
and its value there depends only on `Rd ∪ Wr`), (a) and (b) give the hypothesis `Split` of
the Lean proof of Theorem A8 (`Split.lean::split_of_lemma5`, `::split_computed`), which needs nothing of
the folds; the cone system over `T_v × S_v` reaches a pair iff the action-level system reaches
its valuation (`::cone_reach_iff`). The proof does not read
the code. `Local` is a theorem for the action model read off the slot-level model of Theorem A18
(`proofs/lean/RdraIsh/SymActModel.lean::local_`, under `Built`), whose read and write sets are computed from the
syntax of guards and effects as `action_reads`, `copy_reads` and `effect_writes` compute them,
except that a `Triggered` parameter's existence always counts as read; that the code's actions
are that syntax is read from the code. That `raw_reads` and the folds
meet `FoldData` is a hypothesis. M also: `scripts/check-lean-certificates.sh` dumps every
top-level split of the samples, the domain samples and the corpus with its actions' reads and
writes, and runs on each a checker proved sound for `Lemma5` in Lean
(`proofs/lean/RdraIsh/Lemma5Check.lean::check_sound`); CI's `formal-verify` runs it.

**Definition 4 (extended sub-lifecycle and quotient).** `X` is
`reduce/extended.rs::Extended::build`: `restrict_to(S_v ∪ inputs)` without the havoc of `Triggered`
parameters, with one bit variable per fold group in place of the folded guards, and a free `Rise` and
`Fall` action per bit. An edge of `X` is *silent* when its action is an `S_a` action and a *rise*
otherwise (a restricted `T_a` action that writes an input, or a flip). The run of `X` (under its
own reduction, nested, when that reduction's split passes `inner_faults`, below, and unreduced
otherwise) gives a state set `X_n`, and `reduce/partition.rs::quotient_blocks` returns a
partition `B` of `X_n` meant to satisfy:

- (B1) two states of a block agree on `obs`, the raw inputs, and the bits;
- (B2) divergence-blind stuttering stability under the silent edges: for blocks `B ≠ B'`, either
  every state of `B` reaches `B'` by a path of silent edges whose states before the last are all in
  `B`, or none does (Groote and Vaandrager 1990);
- (B3) strong stability under rises: two states of a block reach the same blocks by one rise.

`R` is `C` with `S_v` replaced by one representative per block (`Reduction::reps`), `T_a` actions run
unchanged, a `T` step that changes the inputs moving the block by one rise per stage
(`Reduction::stages`, `::recanon`; a missing rise panics in `moves_of_into`), and `S_a` actions
replaced by class moves (`Classes::moves`).

For a state `(t, s)` of `C` write `x(t, s) = (s, inp(t))`, the extended state it corresponds to, where `inp(t)` is the input
bytes `Reduction::input_bytes`: the raw inputs of `t` followed by the bits `bits(t)` that
`Reduction::push_bits` computes. `X` may also hold *stubs*: a parent in
`T` of an owner variable in `S_v ∪ inputs` whose existence is not in `S_v ∪ inputs` is kept by
`restrict_to` as an entity of its existence alone, which no action of `X` writes. `x(t, s)` gives each stub the
value of `X`'s first initial state (`Reduction::key` appends that tail), so a stub reads nothing of
`t`. A stub's existence is constant in `X`, absent when a use case creates the parent, so a kept
parameter on a stub whose role needs a present row (`Existing`, `Parent`, `Triggered`) would
not bind where the cone binds it. `Extended::build` therefore binds every such parameter to any
slot (`reduce/extended.rs::bind_stub_params`, which gives it the role `Earlier { step: 0 }` with
no run guard). Only two kinds of action of `X` keep such a parameter: a folded `S_a` action,
where it is one of the fold's `T` parameters, and a rise.
Every build checks the built `X` against this definition (`reduce/extended.rs::StubCheck`): no
parameter of any action of `X` (folded and unfolded `S_a` actions, rises, and the bits' flips)
on a stub needs a present row, `bind_stub_params` binds no parameter of an unfolded `S_a`
action, nor a folded one's outside its fold, and `restrict_to` keeps every fold's key. On a
fault `reduced_with` reduces nothing, so the cone is decided unreduced, with a warning; a debug
or `shadow` build panics (Lemma 6, "Parameters").

**Lemma 6 (the extended system covers the cone).** Write `C°` for `C` without the steps of
the actions outside `T_a` that write nothing. For every `(t, s) ∈ Reach(C)`:

1. an initial `(t₀, s₀)` of `C` gives an initial `x(t₀, s₀)` of `X`, and `x(t, s) ∈ X_n` (up
   to the inner reduction's canonical form);
2. (`C ⇒ X`) an `S_a` step `(t, s) → (t, s')` of `C°` by `a` at binding `b` is a silent edge
   `x(t, s) → x(t, s')` of `X` by `a` at `b`;
3. (`X ⇒ C`) a silent edge `x(t, s) → (s', inp(t))` of `X` by `a` at `b'` is an `S_a` step
   `(t, s) → (t, s')` of `C°` by `a` at some `b` that equals `b'` outside the fold's free `T`
   parameters (the `T` parameters of `a`'s fold other than its key);
4. a `T_a` step `(t, s) → (t', s)` is matched by one rise of `X` per stage of
   `Reduction::stages(inp(t), inp(t'))`, from `x(t, s)` to `x(t', s)`. A step that keeps the
   input bytes has no stage.

`C` and `C°` reach the same states (`Lemma6.lean::coneW_reach_iff`). A step of an action that
writes nothing changes nothing, since an effect leaves every variable outside `Wr(a)` as it is
(`Local`). `X` holds no such action, since `restrict_to` drops an action whose effects write
nothing in `S_v ∪ inputs`. Items 2 and 3 with `C` for `C°` differ only by those
stutters.

*Hypotheses.* The proof is for a flat reduction (no inner reduction of `X`, and `X` not run up
to `H`) and a fold of a parameter (`FoldKey::Param`) with a bit of its own. It reads `C` and `X`
as `proofs/lean/RdraIsh/Restrict.lean` models them:

- a parameter's role is a guard conjunct on its entity's existence (`candidate_slots`);
- each parameter's entity is on a *side*: `S` (existence in `S_v`), *input* (existence in
  `inputs`), *stub* or *dropped* (Definition 4);
- `X` gives a parameter a role (`xrole`): kept on `S` and on an input; `Earlier { step: 0 }`
  for a fold's key off `S` and for a stub parameter of a rise or a folded action whose role
  needs a present row; none on a dropped entity and for `New` on a stub;
- `X`'s guard is those roles, the conjuncts `restrict_to` keeps, and the fold's bit at the
  key's slot (`xguard`);
- a silent edge is an `S_a` action under that guard; a rise is a `T_a` action that writes an
  input, under that guard, which writes the raw inputs, or the free flip of one bit;
- `X`'s initial states are the projections of `C`'s (the initial states below show that the
  code builds them so), and `X` reads a variable outside `S_v ∪ inputs` at the value of its
  first initial state, so a stub reads nothing of `t`.

It takes these facts of every action `a`, the sixteen fields of `Restrict.lean::Lemma6Hyp`. The
last column says how the code meets each one: R and M as in the claims inventory, and "read"
for a reading of the code that this section gives and nothing checks. The R of `reduce/lemma6hyp.rs::lemma6_faults` is for `FoldKey::Param`
folds, in a group that shares a bit or not, and for node folds (`FoldKey::Linked`) in `kept_rd`,
`cover`, `folded_og` and `eff_s`; for node folds the fold fields (`folded_names`,
`other_names`, `eff_names`) are the readings below, and a group's bit is held to the disjunction of its folds' `holds` on the initial states. That check reads the actions' syntax afresh (what a guard or an effect
names, the `T` parameters, which parameters and guards `restrict_to` keeps), not `fold_of`'s
or `restrict_to`'s bookkeeping, and it reads `X`'s own guards and initial states.

| Field | Fact | How the code meets it |
|---|---|---|
| `local_` | `Local`: a guard conjunct reads only `Rd(a) ∪ Wr(a)` and depends only on what it reads; the effect leaves every variable outside `Wr(a)` as it is, and its value on `Wr(a)` depends only on `Rd(a) ∪ Wr(a)` | M: proved for the action model read off the slot syntax of Theorem A18 (`SymActModel.lean::local_`, under `Built`); Kani proves that a predicate reads only its `pred_reads` (T13); every build holds each write a step makes through `Successor` to `Wr(a)`, and a debug or `shadow` build also compares each whole step on BFS's move path with it (A1); the `S` part a reduced cone's rise or class move writes is held to neither (A1's open gap). R: every build checks that the built actions are in that syntax, `WF` and `Built` of `SymActions.lean` (`build/syntax.rs::TransitionSystem::slot_syntax_faults`; a fault stops the build as a tool error). M also: `scripts/check-lean-syntax.sh` dumps every system the models of `core/tests/certify.rs::systems` build (the ones above and oidc-auth, api-contract and incremental-order) and decides `WF`, `Built` and `Hyp` on each with a checker proved sound in Lean (`proofs/lean/RdraIsh/SyntaxCheck.lean::SymAct.Fits.check_sound`, `::SymAct.Fits.local_of_check`), in CI's `formal-verify`; that the dump renames the built system into the Lean syntax faithfully, and that `each_successor` executes the syntax as the Lean semantics does, are read |
| `lemma5` | Lemma 5 (a)(b) | R: `split_faults`; the proof of Lemma 5 above |
| `reads` | Lemma 5 (c), with a fold's reads those of `Fold::reads` | R: `split_faults` checks (c) with `Fold::reads` |
| `shape` | `a`'s guard is its role conjuncts followed by its other conjuncts `og` | M: proved for the slot model (`SymActModel.lean::shape`); R: every build checks that each role binds what `Rows.cand` says (`ParamRole::binds_exists`, `build/syntax.rs`); that `candidate_slots` applies it before the guards is read |
| `new_writes` | a `New` parameter's entity's existence is in `Wr(a)` | M: proved for the slot model under `Built` (`SymActModel.lean::new_writes`); R: every build checks that each `New` parameter of the built system has its `Create` (`build/syntax.rs`), and a restriction keeps a `New` parameter only with its entity's existence, so with its `Create` |
| `kept_rd` | a conjunct `X` keeps reads only `S_v ∪ inputs` | R: every guard of every action of `X` but the guard its fold puts in (a `Param` fold's bit guard, a `Linked` fold's guard with the node replaced) and a flip's reads only `X`'s first variables, `S_v ∪ inputs` (`reduce/lemma6hyp.rs::lemma6_faults`); `restrict_to` keeps a guard only when it reads `S_v ∪ inputs` (P2) |
| `cover` | every conjunct in `og` of an `S_a` action is kept or folded | R: every guard of an `S_a` action outside its fold reads only `S_v ∪ inputs` and names only parameters `restrict_to` keeps (`keepsP`), so the restriction's rule keeps it, and each cone action's action of `X` has as many parameters and guards as that rule keeps, plus the guard its fold puts in and, for a node fold, one parameter (`reduce/lemma6hyp.rs::lemma6_faults`; an action merged into the first of its bit group has no action of `X` of its own and is not counted, see [claims.md, A8](./claims.md#a-cones-of-influence-and-reductions), Open gap); `split_faults` checks the reads too, through `raw_reads`. The tie to `X` is a count: a guard `X` reads in place of another can only add steps, which the replay of every counterexample rejects (N16) |
| `rise_eff` | a `T_a` action's value on an input depends only on `S_v ∪ inputs` | R: a transition's source, a tick's clock and a copy's reads, for every effect or copy onto an input, lie in `S_v ∪ inputs` (`reduce/lemma6hyp.rs::lemma6_faults`); step (c) below says why the other effects read nothing |
| `fold_sa` | a fold is of an `S_a` action | R: `split_faults` |
| `folded_og` | a fold's folded guards are guards of its action | R: each is an index into its action's guards (`reduce/lemma6hyp.rs::lemma6_faults`) |
| `exact` | the bit at slot `c` holds at `t` iff some binding with the key at `c` puts each `T` parameter whose role needs a present row on one and makes every folded guard true; stated for every slot number, where the code has bits for the key entity's slots alone | R for a `FoldKey::Param` fold whose read projection has at most 2^16 points (every value of every slot of the variables `Fold::reads` names, times the key's slots): every build enumerates the projection and compares `holds_fast` at each point with the bit these conditions define, its `T` parameters and their roles recomputed from `S_v` and every binding walked with the key at `c` (`reduce/exact.rs::exact_faults`, after `Lemma6Syntax.lean::holdsB`), and checks that each fold of a group of folds sharing a bit is keyed over as many slots as the bit (`core/tests/reduce.rs::every_fold_bit_meets_lemma_6s_step_a` prints how many folds of its models are larger and asserts no number of them). Read: step (a) below, for a larger `Param` fold and for node folds; M: Kani proves step (a) on the Rust code for the harnesses' folds, a node fold among them (A11); `Twin::FoldHolds` checks `holds_fast` against its reference |
| `folded_names` | the folded guards depend only on the slots of the `T` parameters and the key | R: a folded guard names only the action's `T` parameters, recomputed from `S_v`, and the key, and no guard that names a `T` parameter reads a successor or is a copy (`reduce/lemma6hyp.rs::lemma6_faults`, `Lemma6Syntax.lean::FoldSpec` `folded`, `no_next`); read: `reduce/fold.rs::fold_of` folds only guards that name a `T` parameter, so no folded guard reads a successor, which no check holds for a folded guard whose only parameter is a key outside the `T` parameters |
| `other_names` | no other guard depends on a free `T` parameter's slot | R: no other guard of a folded action names a `T` parameter but the key (`reduce/lemma6hyp.rs::lemma6_faults`); `fold_of` gives up on any other guard that names a `T` parameter, unless it is the link `v[k] = Index(p)`, and then `p` is the key |
| `eff_names` | no effect depends on a free `T` parameter's slot | R: no effect of a folded action names a `T` parameter but the key (`reduce/lemma6hyp.rs::lemma6_faults`, after `effPs`) |
| `eff_s` | a folded action's effect on `Wr(a)` depends only on `S_v ∪ inputs` | R: a transition's source, a tick's clock and a copy's reads lie in `S_v ∪ inputs` (`reduce/lemma6hyp.rs::lemma6_faults`); its other effects write a literal, a slot or a listed choice, the forms of step (c) |
| `bind` | `bind_stub_params` runs | R: `reduce/extended.rs::StubCheck` checks the built `X` against it |

D for all of them at once: `reduce/lemma6.rs::check` and `core/tests/reduce.rs::lemma6_steps_hold` (a helper of three main-only tests) check the lemma
itself on the tested cones (Evidence below).

*Proof.* Steps 1 to 10, each with the Lean theorem it corresponds to
(`proofs/lean/RdraIsh/Lemma6.lean`, namespace `Act.Ext`) and the fields it uses.

1. *Agreement* (`xval_inp`). `x(t, s)` and `(t, s)` give every variable of `S_v ∪ inputs` the
   same value: `x(t, s)` holds `s` and the raw inputs of `t`.
2. *Guards* (`role_of_guard`, `og_of_guard`, `guard_of`; `shape`). `a`'s guard holds at a
   binding iff each parameter's slot is a candidate of its role at the value of its entity's
   existence, and every conjunct of `og` holds.
3. *Kept conjuncts* (`kept_iff`; `shape`, `kept_rd`, `local_`). A conjunct `X` keeps reads only
   `S_v ∪ inputs` and depends only on what it reads, so by step 1 it has the same value at
   `(t, s)` and at `x(t, s)`, at every binding.
4. *Sides of an unfolded action* (`unfolded_side`; `shape`, `local_`, `reads`, `lemma5`). A
   parameter of an unfolded `S_a` action whose role reads its row is on `S` or an input. Its
   role conjunct reads its entity's existence, which is in `Rd(a) ∪ Wr(a)` (`Local`). In
   `Rd(a)`, it is in `S_v` or `inputs` by (c), since `a` has no fold. In `Wr(a)`, it is in
   `S_v` by (a). This derives the stub and dropped cells of the unfolded table.
5. *Roles* (`xrole_cand`, `hstub_sa`, `hstub_ta`; `bind`). Let a slot be a candidate of a
   parameter's role at `(t, s)`. Then it is a candidate of the role `X` gives the parameter at
   `x(t, s)`:
   - on `S` and on an input, the role is the same and the existence has the same value
     (step 1);
   - a fold's key off `S` gets `Earlier { step: 0 }`, which admits every slot;
   - on a stub, an `Earlier` parameter admits every slot, and one whose role needs a present
     row is rebound to `Earlier { step: 0 }` when its action is a rise or a folded action
     (`bind`). Of an `S_a` action only a folded one has such a parameter (step 4);
   - `X` gives no role to a parameter it drops.
6. *Guards, `C ⇒ X`* (`xguard_of_guard`; `exact`, `folded_og`). Let `a`'s guard hold at `b` and
   `(t, s)`. The roles of `X` hold by step 5 and the kept conjuncts by step 3. For a fold, `b`
   itself is a binding with the key at `b(key)` that puts each `T` parameter whose role needs a
   present row on one (its role conjunct, step 2) and makes every folded guard true (they are
   conjuncts of `og`, `folded_og`). So by `exact` the bit at `b(key)` holds at `t`, and
   `x(t, s)` holds that bit.
7. *Effects on `S_v`* (`eff_x`, `eff_agree`; `eff_s`, `local_`, `reads`, `lemma5`,
   `eff_names`). An `S_a` action at `b` writes the same `S_v` values from `x(t, s)` as from
   `(t, s)`. Outside `Wr(a)` both keep their values, which agree by step 1. On `Wr(a)`, the
   value of a folded action depends only on `S_v ∪ inputs` (`eff_s`), and that of an unfolded
   one only on `Rd(a) ∪ Wr(a)` (`Local`), which lies in `S_v ∪ inputs` by (c) and (a); step 1
   gives the rest. Two bindings that agree outside the free `T` parameters give the same
   effect: for a fold by `eff_names`, and an unfolded action has no free parameters.
8. *Item 2* (`s_fwd`). An `S_a` step of `C°` by `a` at `b` has `a`'s guard at `(t, s)`, so `X`'s
   guard at `x(t, s)` and `b` (step 6). `X`'s successor holds the same `S_v` values (step 7)
   and the same input bytes, by the definition of a silent edge. `a` writes no `T_v`
   (Lemma 5 (a)), so the cone's successor is `(t, s')` and `X`'s is `x(t, s')`.
9. *Item 3* (`s_back`; `cover`, `exact`, `new_writes`, `folded_names`, `other_names`, `lemma5`, `local_`). Let
   `X`'s guard hold at `b'` and `x(t, s)`. A binding `b` at which `a`'s guard holds at `(t, s)`
   is built as follows.
   - *Unfolded `a`.* Take `b = b'`. A role that reads no row admits every slot. A parameter
     whose role reads its row is on `S` or an input (step 4), where `X` keeps its role and the
     existence has the same value (step 1). Every conjunct of `og` is kept or folded (`cover`),
     so kept, and holds at `(t, s)` by step 3.
   - *Folded `a`.* The bit at `b'(key)` holds at `t`, so by `exact` some binding `b''` with
     `b''(key) = b'(key)` puts each `T` parameter whose role needs a present row on one and
     makes every folded guard true at `(t, s)`. Take `b` equal to `b''` on the free `T`
     parameters and to `b'` elsewhere. Then `b` equals `b''` on every `T` parameter and on the
     key. An `S` parameter is not free, so `b` binds it as `b'` does, and `X` keeps its role
     (step 1). A `T` parameter is never `New`: by `new_writes` its existence would be in
     `Wr(a)`, so in `S_v` by (a). An `Earlier` one admits every slot, and the others are on
     present rows under `b''`. A folded guard holds at `b''` and depends only on the `T`
     parameters and the key (`folded_names`), where `b` and `b''` agree. Any other conjunct of
     `og` is kept (`cover`), holds at `b'` and `x(t, s)`, so at `b'` and `(t, s)` (step 3), and
     does not depend on the free parameters (`other_names`), so it holds at `b`.

   So `a`'s guard holds at `b` and `(t, s)` (step 2). The cone's successor has the `S_v` values
   `X` wrote, by both points of step 7, and keeps `t`, since `a` writes no `T_v` (Lemma 5 (a)).
   `b` equals `b'` outside the free `T` parameters, which is the relation `Restrict.lean::stands` (the binding rule of the folded table of
"Parameters").
10. *Item 4* (`rise_fwd`, `flips_end`; `rise_eff`, `bind`, `local_`). Let a `T_a` action `a` step from
    `(t, s)` to `(t', s)` at `b`. The stages are the raw inputs of `t'` with the bits of `t`,
    when the raw inputs change, then one flip per bit that differs, in the order of `keys`. If
    the raw inputs change, some input `v` changes, so `v ∈ Wr(a)` (`Local`) and `a` is a rise.
    Its guard holds in `X` at `x(t, s)` and `b` (step 6, with `bind` for the stub
    parameters), and its value on each input is the one it has at `(t, s)` (`rise_eff` and
    step 1), which is `t'`'s. That edge leaves `S` alone and keeps the bits. Then each bit that
    differs is flipped by its free flip, whose guard is only that the bit has the other value,
    and a bit that agrees is skipped. Every key is in `keys`, so the flips end at the bits of
    `t'`.

Item 1 follows by induction on reachability (`Reduction.lean`, `x_reach`). An initial state maps
to an initial state by the model of `X`'s initial states. An `S_a` step keeps `t` (Lemma 5
(a)) and is a silent edge (item 2). A `T_a` step keeps `s` (Lemma 5 (b)) and is a sequence of
rises (item 4). `X` has the shape Definition 4 gives it: a silent edge keeps the input bytes
and a rise keeps `S` (`Lemma6.lean::extended`). Items 1 to 4 are the hypotheses `Lemma6Fwd`, `Lemma6`,
`Lemma6By` and `Lemma6Staged` of the Lean proof of Theorem A8 (`::lemma6_fwd`, `::lemma6`,
`::lemma6_by`, `::lemma6_staged`). ∎

*The parts of the code the proof does not model.* Each has its own argument, except the nested
case.

- *Initial states.* Every build checks that `X`'s initial states are exactly the projections
  of `C`'s onto `S_v ∪ inputs`, each bit at the disjunction of its group's `Fold::holds` at
  that state of `C`, the stubs left out (`reduce/lemma6hyp.rs::lemma6_faults`). Why the code builds them so:
  `X` is `restrict_to(S_v ∪ inputs)` of `C` with the bit variables added.
  `restrict_to` keeps each kept variable's declaration with its start and base, and `C`'s
  initial states are a product over components, so their projection onto `S_v ∪ inputs` is
  `X`'s initial states without the bits (Lemma 2's proof). `split_with` keeps a fold only when
  `fold_initial` gives it one value at every initial state and every slot of its key.
  `Extended::build` sets a bit variable's base to true iff some fold of its group has the
  value true, which is `push_bits`' disjunction at every initial state. So each `x(t₀, s₀)` is
  initial in `X`.
- *Groups of folds sharing a bit.* A group's bit is the disjunction of its folds' `holds`, and
  the `Param` folds of a group share their restricted parameters, guards, effects and key (`Signature::Param`,
  step (a), point 4). In step 6 the fold of the cone's action makes its own `holds` true, so
  the group's bit. In step 9 a true group bit makes some fold's `holds` true, and that fold's
  action gives the cone's step. `X` runs the group's first action, which has the same guards
  and effects, and the lift reads back the variant it stands for (`reduce/mod.rs::Reduction::stands_for`,
  over `Reduction::variants`; the step checks read it through `SilentStep::acts`). The node folds of
  a group share their entity, link variable and body (`Signature::Linked`), so each fold's
  `holds` is the group's bit, and each keeps its own action in `X` (`fold_linked` merges none).
- *Node folds* (`FoldKey::Linked`). Step (a)'s last paragraph and the node rows of the folded
  table: `X` reads `link = q ∧ bit[q]`, which holds for the one `q` the link names when that
  row is present and the body holds there, which is the cone's `∃ e. link = e ∧ body(e)`.
- *Parameter positions.* A binding of `X` keeps the cone's positions in the model. The code
  renumbers a class move's parameters with slot 0 for a dropped one, and step (b) shows that
  the successor does not depend on it.
- *A fold whose key the restriction drops.* The model reads the bit at the key's position
  whatever its side. In the code `split_with` leaves such an action unfolded, and a fold that
  keeps a dropped key is `Fault::KeyDropped`, on which the cone is decided unreduced
  (Definition 4).
- *The nested case.* For a nested reduction `x(t, s)` is in `X_n` only up to the inner
  reduction's canonical form. That needs Theorem A8 of the inner cone at each level, and the
  induction over the depth is named here, not written.
- *A run up to `H`.* When `S` is run up to `H` (A22), `X_n` holds `X`'s states up to `H`'s
  canonical form, and the certificates read the orbit graph, not `X`'s own run. That step is
  A22's, which is a sketch.

*Why the code meets the hypotheses.* The rest of this section reads the code for the fields of
`Lemma6Hyp` marked "read" above: the tables of "Parameters" for the sides and roles, step (a)
for `exact` and for what `fold_of` lets a fold name, step (b) for the parameter positions, and
step (c) for `rise_eff`.

**Parameters.** A step of `C` binds each parameter to a candidate slot of its role
(`explore/moves.rs::candidate_slots`: a present slot for `Existing`, `Parent` and `Triggered`,
any slot for `Earlier`, the lowest absent slot for `New`), and the guards filter the bindings.
`C` at `(t, s)` and `X` at `x(t, s)` must admit bindings with the same successors. The cases
are the product of three things:

- the *kind* of the action: a *folded* `S_a` action (one of `Split::folds`), an *unfolded*
  `S_a` action, a *rise* (a `T_a` action that writes a raw input, which `restrict_to` keeps),
  a *bit writer* (a `T_a` action that writes no raw input but a variable a bit reads, which
  `X` does not hold), and a *steady* `T_a` action (`Reduction::is_steady`: one that writes
  neither, which `X` does not hold either);
- the *side* of the parameter's entity: `S` (its existence is in `S_v`, and with it every
  variable of the entity, Definition 3); *input* (its existence is in `inputs`, so `X` holds
  the entity with its variables in `S_v ∪ inputs`); *stub* (Definition 4); *dropped* (a `T`
  entity that is neither, of which `X` holds no variable);
- the parameter's *role* in `C` (`types.rs::ParamRole`: `New`, `Existing`, `Parent`, `Earlier`,
  `Triggered`), with, for a fold, whether it is the key; a node fold adds a parameter of its
  own, the *node row*.

Four facts settle most cells.

- **(P1) A row of `S` binds alike.** `X` keeps an `S` entity with its slots and variables, and
  the parameter with its role. `x(t, s)` and `(t, s)` agree on `S_v ∪ inputs`, so the
  parameter has the same candidate slots in both, and a guard kept in `X` reads the same values.
- **(P2) A row of an input binds alike, under fewer guards.** `X` keeps the entity and its
  existence, and no function changes the role but `fold_param`, for a fold's key. `x(t, s)`
  holds `inp(t)`, so the candidate slots are the same. `restrict_to` keeps a guard only when it
  reads `S_v ∪ inputs` and names no dropped parameter, so the restriction drops guards and adds none (the guard a fold
  puts in is step 6's): every binding of `C` satisfies the guards `X` keeps.
- **(P3) A row of a stub binds to any slot.** Only the stub's existence is in `X`, and it is no
  variable of `S_v ∪ inputs`, so `restrict_to` drops every guard that reads a variable of the
  stub. `bind_stub_params` gives a parameter on a stub whose role needs a present row the role
  `Earlier { step: 0 }`, which binds any slot with no guard. An `Earlier` parameter binds any
  slot already, and its run guard reads the stub's mark and goes. A `New` one is dropped, as
  on a dropped entity (P4), since its entity's existence is not in `S_v ∪ inputs`.
- **(P4) A row of a dropped entity goes.** `restrict_to_mapped` drops every parameter
  `restrict.rs::keeps_param` rejects (one on an entity it neither keeps nor stubs, and a `New`
  one whose entity's existence it does not hold), and every effect that writes no variable of
  `S_v ∪ inputs`. With `havoc` off, as `Extended::build` calls it, every dropped parameter is
  in `havoced`, a `New` one included, so every guard that names it goes too, also one that
  names a created row by `Term::Index` alone (corpus `cone_rise_names_a_dropped_new_row`); an
  `after` step that names a dropped parameter goes with it. Only a rise has a dropped `New`
  parameter, since an `S_a` action creates rows of `S_v` alone.

(P2) to (P4) only drop constraints, so `X` admits every binding of `C` and perhaps more. A cell
must show that what was dropped does not change the successor, and for a folded action that the
bit says what the dropped guards said. A cell that cannot occur gives the code's reason. The
last column names the test that runs the step checks of the evidence below on a model that
fills the cell (`core/tests/reduce.rs`, with the use case that fills it); each such test
asserts that its models fill its cells and none that cannot occur (`Reduction::param_cells`).
The three tests that fill the tables' cells, `core/tests/reduce.rs::the_reduction_models_bind_where_their_cones_bind`,
`::input_rows_bind_where_the_cone_binds_them` and
`::stub_and_dropped_rows_bind_where_the_cone_binds_them`, are main only.

*Folded `S_a` action.* In `fold_of`, a guard that names a `T` parameter and reads only `T` is a
folded guard. Any other guard that names one must be the link `v[k] = Index(p)`, with `v` a
variable of `S_v`, and `p` is then the key. No effect names a `T` parameter but the key. So a
binding of the `S` parameters, the key at slot `c`, and any slots of the other `T` parameters
has a successor in `C` iff the guards outside the fold hold and the other `T` parameters can be
bound on candidate slots so that every folded guard holds; by step (a) that is the bit at `c`.

| Side | Role | What the code does | Why no successor is lost | Test |
|---|---|---|---|---|
| `S` | any, key or not (a `New` row is never the key: `fold_of` gives up on one) | kept with its role | (P1) | `New`, `Existing`, `Existing` key: `the_reduction_models_bind_where_their_cones_bind`; `Parent`: `stub_and_dropped_rows_bind_where_the_cone_binds_them` (`Grant`); `Triggered`: `input_rows_bind_where_the_cone_binds_them` (`StampIssued`); `Earlier`: none; a `New` key: cannot occur |
| input | key: `Existing`, `Parent`, `Triggered` | `fold_param` gives it the role `Earlier { step: 0 }` and adds the guard `bit[key] = true`; the link guard reads `S_v` and stays | `X` binds the key to any slot its link guard allows and the bit holds at, `C` to a candidate slot its link guard allows and the other `T` parameters complete; by step (a) these are the same slots, and the successor depends on the key's slot and the `S` rows alone | `input_rows_bind_where_the_cone_binds_them`: `Existing` (`StampNoted`), `Parent` (`Grant`, under shops), `Triggered` (`Stamp`) |
| input | not the key: `Existing`, `Parent`, `Triggered` | kept with its role; a folded guard whose reads are all inputs stays beside the bit (P2) | A binding of `C` satisfies every folded guard, so it satisfies the kept ones on the same input values and makes the bit true. A binding of `X` has the bit true, so by step (a) some binding of `C` with the same key satisfies every folded guard, and no effect names the parameter, so the successors agree | `Triggered`: `the_reduction_models_bind_where_their_cones_bind` (`CLAIM_CASE`); `Existing`, `Parent`: `input_rows_bind_where_the_cone_binds_them` (`GrantNoted`, `Grant`, with the desks read raw) |
| stub | key: `Existing`, `Parent`, `Triggered` | as for an input key; `bind_stub_params` rebinds it to `Earlier { step: 0 }`, a role that needs no present row (Definition 4) | as for an input key: the key's presence in `C` is a condition of the bit (`Fold::t_params` marks it), which reads it at `t`, not at the stub | `Parent`, `Existing`: `stub_and_dropped_rows_bind_where_the_cone_binds_them` (`Grant`, `UseNoted`); `Triggered`: `the_reduction_models_bind_where_their_cones_bind` (`ORDER_SHIP`) |
| stub | not the key: `Existing`, `Parent`, `Triggered` | bound to any slot (P3) | the bit stands for the parameter's presence and its guards, and no effect names it | `Triggered`: `the_reduction_models_bind_where_their_cones_bind` (`TRIGGERED_ON_A_STUB`); `Existing`, `Parent`: none |
| dropped | not the key: `Existing`, `Parent`, `Triggered` | dropped with its guards, all folded (P4) | as for a stub | `stub_and_dropped_rows_bind_where_the_cone_binds_them`: `Existing`, `Parent` (`GrantNoted`, `Grant` with the voucher unread), `Triggered` (`UseRung`) |
| dropped | key | cannot occur in a reduction that is used | a linked or assigned key is compared with, or assigned to, a variable of an `S` row whose domain names its entity, and `restrict_to` keeps the parent of an owner variable of `S_v ∪ inputs` as an input or a stub (only owner variables have a `Domain::Instance`, `build/vars.rs`). The acting-row key of `fold_of` (the first written parameter) has no such link, and can be a `T` row no variable of `S_v` or the inputs names. `split_with` leaves such an action unfolded (`Fold::key_kept`, through `restrict.rs::keeps_param`) and recomputes the inputs, so the action reads `T` raw: the key's existence becomes an input and the parameter is an unfolded action's `Existing` row on an input, a row of the unfolded table. Should a fold's key still be dropped, `fold_param` and `fold_linked` leave `X` as it is and the build records `Fault::KeyDropped`, so the cone is decided unreduced (Definition 4) | corpus `cone_fold_key_dropped`; `core/tests/reduce.rs::a_fold_whose_key_the_restriction_drops_leaves_its_action_unfolded` |
| dropped, `S` | node row | cannot occur | the node quantifies over a `T` entity (`as_node`), and its link compares a variable of `S_v` with the bound row (`strip_links`), an owner variable whose parent `restrict_to` keeps as an input or a stub, as for a linked key; should it occur, `split_with` leaves the action unfolded (`reduce/fold.rs::Fold::key_kept` checks the node's entity, its link variable and the `S` parameter), as for a dropped key; should the entity still be dropped, `fold_linked` finds no image of it, leaves `X` as it is, and the build records `Fault::KeyDropped` | — |
| stub, input | node row | `fold_linked` adds a parameter on the node's entity with the role `Earlier { step: 0 }`, and puts `outside ∧ link = q ∧ bit[q]` where the node stood | the link fixes `q` at the row the `S` row names, and by step (a) the bit there is the node's body there | stub: `stub_and_dropped_rows_bind_where_the_cone_binds_them` (`UseOpen`); input: `input_rows_bind_where_the_cone_binds_them` (`Check`) |
| input, stub, dropped | `New`, `Earlier` | cannot occur | a `New` row comes with its `Create` (`build/actions.rs`), and an `Earlier` row with the assignment of its run mark (`run_marks`), which `run_mark_vars` gives every entity of a step before the last; either writes `T`, and `split_at` puts an action that writes `T` in `T_a` | — |

*Unfolded `S_a` action.*

| Side | Role | What the code does | Why no successor is lost | Test |
|---|---|---|---|---|
| `S` | any | kept with its role | (P1) | `the_reduction_models_bind_where_their_cones_bind`, all five roles |
| input | `Existing`, `Parent`, `Triggered` | kept with its role; its guards are raw reads, so in `S_v ∪ inputs`, and kept | (P2), with no guard dropped | `Existing`, `Parent`: `input_rows_bind_where_the_cone_binds_them` (`GrantNoted`, `Grant`); `Triggered`: `stub_and_dropped_rows_bind_where_the_cone_binds_them` (`RingNote`, in another target's cone) |
| input | `New`, `Earlier` | cannot occur | as for a folded action | — |
| stub, dropped | any | cannot occur | `raw_reads` holds the existence of every `Existing` and `Parent` row and the reads of every guard; a `Triggered` row's `GuardWhy::Raised` guard reads its mark, whose `existences` hold the entity's existence; `split_with` makes them inputs. Every build checks it for a stub (`reduce/extended.rs::StubCheck`) | — |

*Rise.* `X` evaluates the rise at `x(t, s)`, which holds `s`; step (c) shows what it writes.

| Side | Role | What the code does | Why no successor is lost | Test |
|---|---|---|---|---|
| `S` | `Existing`, `Parent`, `Triggered` | kept with its role | (P1) | `Parent`, `Triggered`: `the_reduction_models_bind_where_their_cones_bind`; `Existing`: `input_rows_bind_where_the_cone_binds_them` (`GrantNoted`, in another target's cone) |
| `S` | `New`, `Earlier` | cannot occur | the `Create` of a `New` row and the run mark of an `Earlier` row write `S`, and a `T_a` action writes only `T_v` (Lemma 5b) | — |
| input | any | kept with its role | (P2); step (c) | `Existing`: `the_reduction_models_bind_where_their_cones_bind` (`CLAIM_CASE`); `New`, `Parent`, `Triggered`, `Earlier`: `input_rows_bind_where_the_cone_binds_them` (`OpenDesk`, `SheetNote`, `ClosedNote`, `CloseNote`) |
| stub | any | bound to any slot, or dropped if `New` (P3) | any slot includes the one `C` binds; step (c) | `stub_and_dropped_rows_bind_where_the_cone_binds_them`: `Existing`, `Parent`, `Triggered`, `Earlier`, `New` (`SheetNote`, `RingNote`, `PaidNote`, `MarkNote`, `OpenNote`) |
| dropped | any | dropped with its guards (P4) | step (c) | `stub_and_dropped_rows_bind_where_the_cone_binds_them`: all five (`ShopNote`, `ShopOpenNote`, `MemoNote`, `RingNote`, `CloseNote`) |

*Steady `T_a` action and bit writer*, any side and role: `X` holds neither. `R` runs the action
on `(t, ρ)` with `C`'s binding rule. It reads `S_v` only in `obs` (Lemma 5b; `Rd` holds the
existence a present slot's selection reads), so its bindings and successors at `(t, s)` and
`(t, ρ)` agree by (B1). A steady step leaves the input bytes as they are (Theorem A8, point 2).
A bit writer's step that changes the bits has only the flips of step (c) to match, which bind
no parameter of the action (Theorem A8, point 5). Test: the `assert_reduction_exact` tests,
which compare the states on `T_v ∪ obs`; `lemma6_steps_hold` records a steady action's cells
from its steps, and a bit writer's from the steps whose flips it matched.

The cells marked none are reachable as far as the code shows, and no test model fills them; each
uses the argument of its row, which the filled cells of the same row check.

**(a) `Fold::holds` computes the folded guard.** Let `f` be a fold of action `a`. For a key
`FoldKey::Param(k)` and a state `t`, `holds(f, t, c)` holds iff some binding of `a`'s `T`
parameters, with `k` at `c` when `k` is one of them, puts each on a candidate slot of its role
at `t` and makes every folded guard true. Four things make it so.

1. `holds` sets the key to `c` and ranges each other `T` parameter over every slot of its
   entity (`holds_fast`; the reference in `reduce/fold/reference.rs` computes the same).
2. It then requires a present row for each `T` parameter that `fold_of` marks with
   `matches!(role, Existing | Parent | Triggered)`, the key included. That is `candidate_slots`
   for those roles. A `T` parameter of an `S_a` action is never `New` or `Earlier` (the folded
   table's last row), so no other candidate rule arises.
3. It evaluates the folded guards with every parameter outside the `T` ones and the key at
   slot 0. The folded guards name no such parameter: `fold_of` collects the `S` parameters they
   name into `s_keys`, gives up when there are two or when a linked or assigned `T` parameter
   would be the key as well, and otherwise makes the one there is the key. The folded guards read only `T`
   variables and no successor (`fold_of` gives up on one that reads the successor or is a copy),
   so they read `t` alone.
4. A group's bit is the disjunction of its folds' `holds` (`Reduction::push_bits`). The folds of
   a group share their restricted parameters, guards, effects and key (`Signature::Param`), so a
   step of any of them at `c` is a step of the group's first action in `X`, which
   `SilentStep::acts` and `lift` read back as the variant it stands for.

For a node fold (`FoldKey::Linked`), `holds` is the row's presence and the body at it. `C` reads
the node as `∃ e. link = e ∧ body(e)`, and `Pred::Exists` ranges over present rows only
(`expr.rs::quantify`). The link comparison reads the owner's domain, so an unlinked optional
owner names no slot on either side (`expr.rs::compare`). `X` reads `link = q ∧ bit[q]`, which
holds for the one `q` the link names when that row is present and the body holds there.

**(b) A dropped `T` parameter bound to slot 0 loses no successor.** `Extended::cone_params`
renumbers a class move's parameters into the cone's, with slot 0 for a parameter the
restriction dropped. It is called in `Quotient::of` alone, on the class moves of `R`. A class
move's successor is the state with its `S` part replaced by the target class's representative
(`moves_of_into` writes `reps[to]`), whatever the parameters. `Quotient::of` keeps one move per
`(class, action, parameters, target)`, so two moves of `X` that differ only in a dropped
parameter's slot leave the same target. The TLA+ printer reads only the targets of each `S`
action's class moves (`emit/tla/module.rs`). The lift does not read them either: it takes
the parameters of the path in `X`, and for a folded or merged action, or one whose parameters
the restriction renumbered (`Reduction::in_cone_params` is false), it finds the cone's move to
the same state among `plain_moves`, checks it with `is_move` (A16), and prints that one. An
unfolded `S_a` action drops no parameter (its table above), so its parameters are the cone's.
The one reader of a class move's parameters by the cone action's numbering, the reason
`cone_params` renumbers them, is the BFS's view bookkeeping, `explore/bfs.rs::Bfs::observe`:
for each written row of the action outside `S` it compares the row's pattern before and after
the step (`core/tests/reduce.rs::a_class_move_of_a_folded_action_binds_the_cones_params` runs such class moves end to end, on an invariant's cone, where no view is gathered). A class move
writes no `T` variable, so at whatever slot a dropped parameter points, that row is present on
both sides with the same columns or absent on both, and `observe` records nothing for it (a
`shadow` build asserts the first case, `Twin::UnchangedRow`). In `R` slot 0 is a label on an
edge whose successor is right.

**(c) A rise writes what the `T` step writes.** Let `(t, s) → (t', s)` be a step of `C` by a
`T_a` action `a` at a binding `b` that changes the input bytes. Some effect of `a` writes a raw
input when the raw inputs change, so `restrict_to` keeps `a`. Bind its restriction in `X` at
`x(t, s)` as `b` binds the kept parameters, as the rise table allows. The guards `X` keeps hold
there by (P1) and (P2), and they are a subset of `C`'s. The effects `X` keeps are those that
write `S_v ∪ inputs`, which for a `T_a` action are the inputs (Lemma 5b). Each but a `Tick`
writes a variable `v` of the row of its parameter `p`. The existence of `v`'s entity is an input (`split_with`
adds the existences of every input), so `p` is a row of an input and keeps its slot `b(p)`. The
value written is:

- a literal (`Rhs::Lit`), or a slot (`Rhs::Param(q)`). Only an owner variable takes a slot (the
  builder's `Rhs::Param` sites, in `build/links.rs`, all assign owners), and its parent's existence is an input by `existences`, so `q` is a row of an input and keeps `b(q)`;
- for a `Transition`, an arm's target, chosen by `v`'s own value, which `x(t, s)` holds;
- for a `Choose`, one of its listed values;
- for a `Create`, presence at `b(p)`, the lowest absent slot of an input existence in both
  systems; for a `Delete`, deletion at `b(p)`, with the row's columns reset, none of which is an
  input, since `monotone_vars` makes a deleted entity's columns cyclic;
- for a `Tick`, `now + 1` up to `int_max`, read from `now` itself: when `now` is an input
  (`monotone_vars` counts the clock as rising), `restrict_to` keeps it as `X`'s clock, and
  `x(t, s)` holds `t`'s value.

`GuardWhy::ArmCondition` and `GuardWhy::Copy` guards filter the successors, and `X` keeps those
that read `S_v ∪ inputs` only, so it keeps `C`'s successor on the inputs among its own. So `X`
has an edge from `x(t, s)` to the state with `s`, the raw inputs of `t'`, and the bits of `t`:
the first stage of `Reduction::stages`. Each later stage flips one bit slot by the free `Rise`
or `Fall` of its group (`reduce/extended.rs::flips`, a parameter that binds any slot and a guard on
the bit alone). A step that changes only bits, with the raw inputs unchanged, has only these
stages. No stage changes `s`, since a `T_a` action writes no `S_v`.

*Evidence.* P-full for a flat reduction, relative to the fields of `Lemma6Hyp` (the proof and the
parts it does not model, above); P-sketch for a nested reduction, whose induction over the depth
is not written, and for one run up to `H` (the last part not modelled, above). M: the Lean proof below. R: the fields the table marks R. D: the `S_a` half is checked against the cone's own step
relation, in both directions, on every reachable state of every complete reduced cone that folds
(`core/tests/reduce.rs`). `::reduced_domain_cones_hold_each_fold_bit_where_its_action_runs` (release jobs): the
bit holds at the slot every move of a folded action binds its key to (for a node fold, the row its
link names), and every move of an `S_a` action, folded or not, is a silent step of `X` from
`x(t, s)` to the same state by an action the step stands for, so `X` drops no step. `::reduced_domain_cones_step_by_a_true_fold_bit_only_where_the_cone_steps` (release jobs):
from the state's projection `x(t, s)` (`reduce/mod.rs::Reduction::key`), every silent step of `X` is a move of `C`
to the same state, by an action the step stands for, with the params it binds outside the folded
`T` params, so a true bit adds no step. Both run on the domain samples' 71 folds at 1 and 2
instances, about 3,100 moves each, none of which binds a key past slot 0;
`core/tests/reduce.rs::case_fold_bits_hold_exactly_where_their_actions_run_past_slot_0` (release jobs) runs both on the case fold at 2
and 3 instances. A bit planted false at slot 1
fails the first, and one planted true at a present row 1 fails the second.
`::a_triggered_param_on_a_stub_binds_in_the_extended_sub_lifecycle` (main only) runs both halves on a fold
with a `Triggered` parameter beside its key on a stub, at 1 and 2 instances, and checks that the
reduced cone finds the cone's violation, decides what the cone decides
(`assert_reduction_exact`), and that every reduced state's path lifts to a real path of the
cone. `::a_rise_with_a_param_on_a_stub_is_a_rise_of_the_extended_sub_lifecycle_shard_0` to
`_shard_3`, for a rise with a `Parent` parameter on a stub, at 1 and 2 instances, check through
the two halves of `assert_reduction_exact` (`assert_reduction_exact_in`, without and with S
forced up to `H`, one a shard) that the reduced cone decides what the cone decides (the states
on `T_v ∪ obs`, the views and the verdicts) and that its traces lift.

The matrix of "Parameters" has its own three tests, which run the helper `lemma6_steps_hold`
on every complete reduced cone of their models, folded or not. It runs both halves above, and
the rise half: from every reachable state, every `T` step that changes the input bytes is a
rise of `X` by the same action to the successor's raw inputs, then one flip per bit slot that
changes (`SilentSteps::rises_through`); the same step with an `S` variable of the successor
moved must be no rise, which shows the check reads the state it is given. `core/tests/reduce.rs::stub_and_dropped_rows_bind_where_the_cone_binds_them`
and `::input_rows_bind_where_the_cone_binds_them` (both main only) run it at 1 instance on models built to fill
the cells with a row on a stub, a dropped entity, or an input.
`::the_reduction_models_bind_where_their_cones_bind` (main only) runs it at 1 and 2 instances on the models
of the tests above, `RISE_ON_A_STUB` among them. Each asserts the cells that the actions these checks ran on fill
(`Reduction::param_cells`) and that none fills a cell the matrix rules out. In every build, `moves_of_into` panics when the
representative of a class lacks a rise a `T` step needs. Corpus cases
`cone_triggered_param_on_a_stub` and `cone_rise_param_on_a_stub` hold BFS and TLC to the cone's
counterexample on both. `core/tests/reduce.rs::a_param_left_on_a_stub_makes_the_cone_decide_unreduced` drops
`bind_stub_params` on those two cases: the check names `Issue`'s and `Note`'s parameter, and the
cone is decided unreduced, with the cone's verdicts. `::no_extended_sub_lifecycle_leaves_a_param_on_a_stub`
builds the top-level `X` of every target and property cone of the samples, the domain samples
and the corpus, with and without inputs, and the check passes on each.
`::a_fold_whose_key_the_restriction_drops_leaves_its_action_unfolded` runs corpus case
`cone_fold_key_dropped` at 1 and 2 instances: `GrantNoted`'s fold would be keyed by its acting
`Existing` Desk row, which `restrict_to(S_v ∪ inputs)` drops; the split leaves it unfolded with
Desk's existence an input, the check passes, and `assert_reduction_exact` holds; with the
unfolding dropped, the check names the key (`Fault::KeyDropped`) and the cone is decided
unreduced, with the cone's verdicts. `core/tests/reduce.rs::a_rise_guard_on_a_dropped_new_row_goes_with_the_row`
runs corpus case `cone_rise_names_a_dropped_new_row`, a rise whose condition joins a row of
`S_v` to the order it creates, which `X` drops with that guard, through
`assert_reduction_exact` at 1 and 2 instances.
`reduce/extended.rs::tests::a_stub_param_no_fold_or_rise_stands_for_is_left_and_reported` counts
`Note`'s rise among the `S_a` actions: `bind_stub_params` leaves its parameter's role, and the
check reports it as unfolded.

The whole lemma, rises included, is checked step by step by `reduce/lemma6.rs::check` on every
reduced target and property cone whose unreduced cone completes under 200,000 states, nested
reductions included (`core/tests/reduce_steps.rs`). It explores `X` plainly and maps each state
of `C` to `x(t, s)` by `Reduction::key`. Every reachable state maps into `Reach X` (an initial one
to an initial state of `X`). Every `S_a` step of `C` is a silent edge of `X` by an action that
stands for it, or leaves `x` unchanged. Every `T_a` step leaves `S_v` alone, and one that changes
the input bytes is a rise of `X` at each stage of `Reduction::stages`, ending at `x(t', s)`.
Every silent edge of `X` from `x(t, s)` other than a self-loop is the image of an `S_a` step of
`C` from `(t, s)`. It then checks Theorem A8's relation without the reduction's class tables: it
computes the blocks of `Reach X` again with the sweeps of `reduce/partition/reference.rs` from the
projection on `obs`, the raw inputs and the bits, labels each state of `C` and of `R` by its `T`
part and the block of its `X` state, and requires the two runs to have the same labelled states,
initial labels and labelled edges up to stuttering. `core/tests/reduce_steps.rs::reduced_cones_step_as_their_cones_step` (release jobs)
runs it on every corpus case at its flags and on every sample root at the flags of its `// expect
verify` lines: at least 53 reductions, at least 10 of them nested (the floors the test asserts), all with the class level; the reduced
cones whose unreduced cone does not complete under 200,000 states are counted and not checked.
`::the_stub_cases_step_as_their_cones_step_shard_0` to `_shard_3` run it on `cone_triggered_param_on_a_stub` and
`cone_rise_param_on_a_stub`, and again with `bind_stub_params` dropped in the `X` the check
builds: the first then fails on an `Issue` step that has no silent edge in `X`, and the second on
a `Note` step that has no rise. `::a_removed_class_move_fails_the_class_level` removes the class moves of one class the
reduced run reaches, and the class level fails. `scripts/reduction-diff.py lemma6` runs the
check on random models: CI runs it on the 522 PR seeds and requires at least 300 of them to
have a reduced cone whose unreduced cone completes (`--min-reduced 300`). The check
shares `Reduction::key` (and so `Fold::holds`), `Extended::build` and the step relation with the
code it checks.

TLC checks the first conjunct of the lemma and the `C ⇒ R` half of Theorem A8's correspondence on every reached state of
each of the 23 reduced corpus cones
(`cli/tests/engine_corpus.rs::tlc_refinement_holds_on_every_reduced_cone_of_the_corpus`,
[tlc-agreement.md](./tlc-agreement.md#the-reduction-step-by-step)), with its own semantics of
the unreduced cone: each state's key is a state of `X_n`, and each `S_a` step and rise of the
cone is a class move or a rise of the printed reduced module, or a stutter. With the stub
parameters left unbound and the stub check off, it fails on both stub cases at the step `X`
drops (`Issue`, and `Note`'s rise).

M: `proofs/lean/RdraIsh/Lemma6.lean` proves items 1 to 4 from `Lemma6Hyp` over the model of
`Restrict.lean`, step by step as above, and `Lemma6Example.lean` discharges `Lemma6Hyp` on a
model with a folded action whose free `T` parameter is on a stub, an unfolded action with a kept
conjunct, and a rise with a parameter on a stub. With `bind_stub_params` off, the `C ⇒ X` half
fails there (`stub_bug`). The Lean proof reads the model, not `Extended::build`, and the tests
above are evidence on their models and bounds. Points 2, 3 and 5 of cone-soundness.md, "Proof obligation", use the
lemma, and the paragraph after them states it.

**Theorem A8 (the reduced cone is stuttering equivalent to the cone).** Assume Lemma 5 (a)(b),
Lemma 6, the shape of `X` (a silent edge keeps the input bytes, a rise keeps `S`), and (B1) to
(B3) for `B` on the reachable states of `X`, with the representative of each block a reachable
state of it. For `R`'s `T` move by `recanon` (point 5) assume also the rise table: every rise of
a representative is entered under its block and the input bytes it ends at. Let `(t, s) ~ (t, ρ)` when `ρ` is the representative of the block of `x(t, s)`.
Then `~` is a divergence-blind stuttering bisimulation between `C` and `R` that preserves `T_v`,
`obs`, and the action label of every `T_a` step. Consequently `C` and `R` agree on:

1. which valuations of `T_v ∪ obs` are reachable (invariants, `always`, witnesses, vacuity). The
   inclusion of `C`'s in `R`'s, which every `ok` of an invariant reads, needs every `S_a` step of
   `C` to be a silent edge of `X`, including the steps whose parameters lie on a stub (Lemma 6,
   "Parameters");
2. which `T_a` action labels an edge from a state with given `T_v ∪ obs` values (`NeverRuns`, arms
   taken, `after` assertions on `T_a` actions);
3. whether from every reached state some path takes an edge that changes given `T_v` values
   (deadlocks, as [semantics.md, D25](./semantics.md#d25) defines them: a silent cycle counts
   as stuck, which this divergence-blind bisimulation keeps);
4. every property `P` whose reads are in `T_v ∪ obs` and whose fair actions are in `T_a`, under
   `Plain`.

*Proof.* Five points, numbered as in cone-soundness.md, "Proof obligation", with Lemma 6 made
explicit. Each names the Lean theorem it corresponds to (in `Reduction.lean` unless another
file is named). First, `x(t, s)` is a reachable state of `X` for every reachable `(t, s)` (item 1
of Lemma 6, `x_reach`), so (B1)–(B3) apply to it, and the representative `ρ` of its block is
reachable, in that block, and agrees with `x(t, s)` on `obs` and the input bytes by (B1)
(`rep_facts`).

1. Related states agree on `T_v` (same `t`) and on `obs` (B1) (`rel_preserves_obs`).
2. A `T_a` step that leaves the *input bytes* unchanged. The input bytes are
   `Reduction::input_bytes`: the raw inputs followed by the bits `Reduction::push_bits`
   computes. A step that changes only a bit, with the raw inputs unchanged, is treated under
   point 5, where `Reduction::stages` gives it a stage of its own. The step reads `S_v` only in
   `obs`, keeps `S_v` and writes `T_v` only (Lemma 5 (b)), and `ρ` agrees with `s` on `obs`, so
   it is enabled at `(t, s)` iff at `(t, ρ)`, with the same successors on `T_v`, and the block
   of `x` is unchanged (`sim_forward` and `sim_backward`, the `T_a` case with no stage).
3. An `S_a` step `(t, s) → (t, s')`: by Lemma 6 (item 2) it is a silent edge of `X`. If
   `x(t, s')` is in the same block it is a stutter of `R`. Otherwise it enters a block `B'`;
   by (B2), applied to `x(t, s)` and `ρ`, a silent path from `ρ` through its own block enters
   `B'`, and its last edge is a class move of `R` into `B'` (`sim_forward`). Conversely a class
   move from `(t, ρ)` into `B'` comes from such a path from `ρ`; by (B2) a path from `x(t, s)`
   through its block enters `B'`. Each of its edges keeps the input bytes (the shape of `X`),
   so it starts at some `x(t, s₁)`, and by Lemma 6 (item 3) it is an `S_a` step of `C` from
   `(t, s₁)`, whose states before the last are related to `(t, ρ)` (`lift_silent`,
   `sim_backward`).
4. Every initial `(t₀, s₀)` is related to `(t₀, rep(block(x(t₀, s₀))))`, which is how
   `Classes::init` builds `R`'s initial states; `R` has no other (`init_forward`,
   `init_backward`).
5. A `T_a` step `(t, s) → (t', s)` that changes the input bytes (a raw input, a bit, or both):
   by Lemma 6 (item 4) it is a sequence of rises from `x(t, s)` to `x(t', s)`, one per stage of
   `stages`. By (B3), applied stage by stage (`b3_star`), `ρ` has a sequence of rises whose
   states lie in the same blocks. A rise keeps `S` and ends at its stage's input bytes, and by
   (B1) a block fixes the input bytes, so the end of `ρ`'s sequence is in the block of
   `x(t', s)`. `recanon` folds the rise table over the stages: from a block it takes the block
   the representative's rise to the next stage's input bytes enters, which the rise table
   holds, and the representative of that block rises alike by (B3). So `recanon` gives the
   block of `x(t', s)` (`Stages.lean`, `recanon_of_through`, `staged_step_iff`). The step is
   enabled at `(t, ρ)` as in point 2. Conversely a `T_a` move of `R` from `(t, ρ)` is a step
   of `C` from `(t, s)` by Lemma 5 (b), and by the same argument it ends at the block of
   `x(t', s)` (`sim_backward`). A fold is covered by the same argument with its bit in place of
   the variables it folds: the bit is among the input bytes, and Lemma 6 relates the folded
   action's steps to it. The monotone rule is not used here: it bounds the input histories,
   which keeps the extended system finite and small.

Points 1 to 5 make `~` a divergence-blind stuttering bisimulation that preserves `T_v` and `obs`
(`a8_dbsb`), and branching, with each `T_a` step showing its action and binding on both sides,
since points 2 and 5 take the same action at the same binding (`ReductionLabels.lean`,
`a8_branching`; with `recanon`, `Stages.lean`, `a8_staged`).

Items 1 to 3 of the consequences are existential statements over finite paths labelled by
`T_v ∪ obs` and `T_a` actions, which a stuttering bisimulation preserves (Browne, Clarke and
Grumberg 1988; for the divergence-blind variant, De Nicola and Vaandrager 1995). In Lean they
are `a8_holds_iff` (1) and, in `ReductionLabels.lean`, `a8_reachable_obs_iff` (1),
`a8_edges_iff` (2) and `a8_stuck_iff` (3), whose change relation is irreflexive, as D25's is. For item 4, a behavior of `C` that steps
inside one block forever maps to a behavior of `R` that stops there. Under `Plain` a stop is
allowed iff no fair instance is enabled; fair instances are `T_a` actions (Lemma 5e), their
enabledness reads `T_v ∪ obs`, which is constant on the block, so if one were enabled the `C`
behavior, satisfying `Fair_P`, would take it and leave the block's image. The converse lifts a
stop of `R` to a stop of `C` at the same `T_v ∪ obs`, and a cycle of `R` to an infinite `C`
behavior by point 3, segment by segment (`Plain.lean`: `a8_plain_sound`, that the property on `R`
gives it on `C`, from the `C ⇒ X` half of Lemma 6; `a8_plain_complete`, the converse, with
`seg_exists` for the segments; `a8_plain_iff`, for `□(trig ⇒ ◇goal)` under `Fair_P` over infinite behaviours). ∎

*The nested case.* When `X` is itself reduced, the partition is that of the inner run read
through each level, and `Nested.lean::a8_nested` proves the theorem for it by induction on the
depth, from each level's A8 and an inner map between the levels, with the outer
representative a reachable state of `X`. The code takes the outer representative among the
inner run's states, whose `S` bytes are an inner representative's, and reads the outer class
moves and rises on the inner run. The steps that tie these to `X` (the inner split's
certificate below, the inner partition's (B1), and Theorem A8 of the inner cone for the
representative's inner `T` part) are named, and no argument assembles them. So the theorem
is proved step by step for a flat reduction and sketched for a nested one or one run up to `H`.

What the proof does not cover is `WF_vars(Next)`, which a stop inside a diverging block violates;
the next section treats it.

*Hypotheses and code.* (B1)–(B3): `reduce/partition.rs::quotient_blocks`, certified by
`reduce/partition/certificate.rs::stable` before use (below), or, on the symbolic route,
the refinement of `symbolic/partition/`, which no certificate checks ([A30](#the-partition-read-off-the-symbolic-set));
Lemma 5: `split_at`, `split_with`, certified by `reduce/lemma5.rs::split_faults` before use; Lemma 6: `Extended::build`, `reduce/fold.rs`; the checks a
reduced cone keeps: `drop_unreadable_checks` (A14).

*Evidence.* P-full for a flat reduction (no inner reduction of `X`, and `S` not run up to
`H`), relative to the hypotheses above: Lemma 5 (a)(b),
checked at run time on each split (R) and proved above; Lemma 6, proved above from the fields of
`Lemma6Hyp`, of which the table there says which are checked and which are read from the code;
the shape of `X`, which Lemma 6's proof derives; (B1)–(B3) with a reachable representative,
certified on each partition the explicit route gives the reduction (R, and below); and the rise table, certified on
each explicit run of `X` (R, below). On the symbolic route neither is certified: both rest on
A30, which is a sketch. P-sketch for a nested reduction (the nested case above) and for one whose `S` is run up to
`H`, where `X_n` holds `X`'s states up to `H` and the certificates read the orbit graph
(A22, a sketch). For Lemma 5:
`reduce/lemma5.rs::a_planted_split_fails_the_clause_it_breaks` plants a split that breaks
each clause, (d)'s order and the side rule in turn, the last two through the switches
`acyclic_cycles` and `split_sides`, on which a reduced cone is decided unreduced; `core/tests/reduce.rs::every_split_passes_its_check` checks
every top-level split of the samples, the domain samples and the corpus cases, with and without
inputs. M: `Twin::Partition` (worklist against
sweeps), `Twin::Stable` (the certificate against `reference::stable`), `Twin::ClassMoves`, `Twin::FoldHolds`, the `shadow_assert!` that a steady action leaves the
inputs. M also: the Lean proof in `proofs/lean/` proves the theorem and its four
consequences from Lemma 5 (a)(b), Lemma 6, the shape of `X` and (B1)–(B3) as hypotheses:
`ReductionLabels.lean::a8_branching` (the relation is a divergence-blind branching
bisimulation that keeps every `T_a` label, with its binding), `a8_edges_iff` (consequence 2),
`a8_stuck_iff` (consequence 3), `Plain.lean::a8_plain_iff` (consequence 4, for
`□(trig ⇒ ◇goal)` under `Fair_P` over infinite behaviours), `Stages.lean::a8_staged` (point
5 with `recanon` over the stages), and `Nested.lean::a8_nested` (a nested `X`, by induction
on depth). `Lemma6.lean::a8_actions` derives the hypotheses `Split`, Lemma 6 and the shape of `X` over the action model (Lemma 6's evidence), so A8 with `recanon` holds there from `Lemma6Hyp`, (B1)–(B3) and the rise table; it does not derive Lemma 6 from the code. In the nested case its outer
representative is a reachable state of `X` and its outer class moves and rises are read on
`X`, where the code takes an inner representative and reads them on the inner run.
R: every build checks three hypotheses the
Lean proof takes (`reduce/hypotheses.rs`) before the reduction is used: `inner_faults` before `X` is explored by either route,
`layout_faults` once the classes are made, whichever route made them, and `rise_faults` on each
explicit run of `X` (the symbolic route of A30 has its own check of the rises, `Classified::Untrusted`). On a fault of `rise_faults` or `layout_faults` the
cone is decided unreduced, with a warning; a debug or `shadow` build panics. One fault of the rise table is a panic in every build on the explicit route, a tool failure with no verdict: two rises of a class's representative to the same input bytes that enter different classes fail `of_graph`'s `assert!` (`a rise is a function`) before `rise_faults` is read; on the symbolic route that fault decides the cone unreduced, with a warning (`Classified::Untrusted`). The run is `X`'s own when `X` has no inner
reduction and is not run up to `H`, and there the checks are the Lean hypotheses literally.
Otherwise they read the graph `of_graph` reads, the inner run or the orbit graph, and the step
from it to `X` stays argued. An unobserved `S` has no rise table to check.

- `rise_faults` checks the rise table (`RiseTable`) and `X`'s side of the stages
  (`Lemma6Staged`), and, for A10, `succ_covers`' conclusion on every rise edge
  (`Hypothesis::Monotone`). Each rise of a class's representative sets the raw inputs or flips one
  bit slot, and `stages` lists it as exactly one stage, or keeps the input bytes and has none. The table holds exactly the rises of
  each class's first state, the representative, under the input bytes they end at and with
  the class they enter. That every other state of the class rises as the representative does
  is (B3), which the stability certificate below checks.
- `layout_faults` checks that the engines read the input bytes with `X`'s raw width and length.
- `inner_faults` checks the inner split of a nested reduction. Every rise is in its `T_a`, and
  every `obs` variable and input of `X` is on its `T` side or in its `obs`. With the inner
  partition's (B1) and Lemma 5 (b) of the inner split, this fixes on the inner class the
  representative's `obs` and input bytes, which rises it takes, and the input bytes they end
  at. It does not fix the block a rise enters, which the code reads on the inner run.
  `Classes::of` runs the check before it explores `X`, and uses a nested reduction only when
  it passes. Where the nested reduction fails it and the run has the cell budget off
  (`Caps::cell_budget`, A13), the nested reduction under the budget is tried in its place,
  unless no reduction on the way passed the budget: that one is then the same.
  Where the nested reduction under the budget fails it, `X` runs unreduced, which asks
  nothing of an inner split, and the cone still reduces: at one instance, under the budget,
  the nested reduction of microblog-oidc's Like cone puts `MemberAccount._exists`, an input
  of `X`, in its `S` outside its `obs`
  (`core/tests/reduce.rs::a_nested_reduction_that_puts_an_input_in_s_runs_that_s_unreduced`:
  no check fails and the cone reduces). So no fault of this check reaches a reduction but a
  planted one, on which the cone is decided unreduced, with a warning.

The checks recompute what they check from the run's edges, the state bytes and the split's
sets. They do not show that a `T_a` step of `C` has rises through every stage it lists: a
missing stage is a `recanon` miss in `moves_of_into`, which panics in every build.
`reduce/hypotheses.rs::tests::a_planted_stage_or_rise_table_fails_its_check` plants faulty stages
and tables. `::a_planted_fault_makes_a_reduced_cone_decide_unreduced` (main only) plants six faults, each caught by a check in `of_graph` or `Classes::of` (five planted there, and
`writes_from_base` in the split's write graphs, `reduce/split.rs::write_graphs`), and sees the
cone decided unreduced.
`core/tests/reduce.rs::every_quotient_passes_the_checks_of_its_hypotheses` (main only) reduces every cone
of the samples, the domain samples and the corpus cases at `Bounds::STATES`, rises and nested
reductions included.
D: `core/tests/reduce.rs::reduced_cones_decide_what_the_cones_decide`,
`::reduced_domain_cones_decide_what_the_cones_decide` (release jobs), `::a_violation_behind_the_sub_lifecycle_lifts_to_a_longer_real_trace`;
`scripts/reduction-diff.py`; `cli/tests/engine_equivalence.rs` on reduced cones.

**On (B1)–(B3).** `quotient_blocks` starts from the blocks of `obs` and
inputs (B1) and refines them with a worklist of splitters (`Refiner`), each splitter's pass
splitting blocks by the silent edges into it and then by the rises into it. When a block holds
a silent cycle, the cycles inside blocks are contracted to one node each first (`Inert`), the
silent edges refine the contracted graph, and the rises then split blocks by the set of blocks
each state reaches by one, the refinement going on from the parts, until a split leaves every
block as it was; a rise split that cuts a contracted cycle starts over from its blocks. The reference
(`reduce/partition/reference.rs`) computes the same definition by sweeps: every block a splitter in
each sweep, the loop ending only when a sweep splits nothing, so its output satisfies (B2) and (B3)
when it returns. A `shadow` build compares the worklist's partition with the sweeps' up to
2,500,000 states (`SHADOW_CAP`).

`reduce/partition.rs::of_graph` certifies, in every build, each partition before the
reduction uses it, with `reduce/partition/certificate.rs::stable`: (B1) every block lies inside one
block of the labels the partition starts from; (B2) for every block as a splitter, the states
it marks by the two rules of `Sweep.lean::Marked` (outside the splitter with a silent edge into
it, or a silent predecessor in its own block of a marked state, self-loops left out) are all or
none of each block; (B3) every state of a block enters by a rise the same set of blocks as the
block's first state. Its twin `reference::stable` reads (B2) off one sweep of
`stuttering_blocks` with every block a splitter, which splits nothing exactly when every
splitter's marking is all or none of each block; a test build holds every verdict of `stable`
to the twin's, and a `shadow` build those on at most 2,500,000 states (`Twin::Stable`). A partition that fails is reported as a tool bug on stderr and
replaced by the sweeps' partition, which must pass `reference::stable` and a second reading of
(B2),
`reference::marking_splits_nothing`: for each splitter it marks the states by the two rules of
`Sweep.lean::Marked` alone, without `stuttering_blocks`, and checks that the marked set is closed
under them and holds all or none of each block, which gives (B2) by `Sweep.lean::b2_of_marking`.
A fallback that fails decides the cone unreduced. So (B1)–(B3) hold of every partition the
explicit route gives a reduction; a partition the symbolic route reads off the engine's set
rests on [A30](#the-partition-read-off-the-symbolic-set) instead.

**Proposition (the certificate gives (B1)–(B3)).** Let the run be complete: its states are the
reachable states of a flat `X`, numbered, its silent edges and rises are exactly `X`'s between
them, and two states with the same initial label agree on `obs` and the input bytes
(`proofs/lean/RdraIsh/Sweep.lean::Complete`). If a partition passes `stable`, then it meets
(B1)–(B3), and the first state of each block is a reachable state of it
(`Sweep.lean::stable_of_cert`).

*Proof.* (B1): two states of a block have the same initial label, so they agree on `obs` and the
input bytes. (B2): a sweep marks, for a splitter `B'`, the states outside `B'` with a silent
edge into it and, backwards, the states with a silent edge to a marked state of their own block
(`Sweep.lean::Marked`). By induction on the marking, a state is marked iff a silent path through
its block followed by one silent edge leaves it into `B'` (`Sweep.lean::marked_iff`; the path
lies in `X` because the run is complete). A sweep that splits nothing marks all or none of each
block, which is (B2). (B3): every state of a block enters by a rise the blocks its block's
first state enters, so any two states of a block enter the same blocks, and a rise of the run
is one of `X`. The first state of a block is a state of the run, so reachable, and in its
block. ∎

A `Stable` partition passes the check when the labels are exactly the values of `obs` and the
input bytes (`Sweep.lean::cert_of_stable`).
`Sweep.lean::check_sound` proves a Boolean checker over the run's lists sound for the same
check. Read from the code and not proved: that the marking of `reduce/partition/certificate.rs::stable` computes
the marked set, for the worklist's partition (the fallback is certified by
`marking_splits_nothing` too, and `reference::check` holds every worklist partition to it in a
test build, and those of at most 2,500,000 states in a `shadow` build), and that the run is
`X`'s reachable graph.
Coarseness is not certified and is not needed: a finer stable partition is still a
bisimulation. Evidence: `reduce/partition.rs::the_stability_certificate_rejects_a_partition_that_is_not_stable`
(a partition that mixes labels, one where a block's states reach different blocks silently, one
where they rise into different blocks, and a silent cycle without an exit beside a state that
leaves, each against `certificate::stable` and against its twin),
`reduce/partition.rs::the_certificate_gives_the_verdict_of_its_twin` (the two verdicts agree on 600 random graphs,
on the coarsest partition and on six others, stable or not),
`::the_marking_rejects_a_partition_a_sweep_splits` (the second reading, `reference::marking_splits_nothing`, on hand-written cases: a block whose states reach different blocks silently, also through a path inside the block, a silent cycle without an exit beside a state that leaves, and an edge past the run's states),
`reduce/partition.rs::a_fallback_partition_that_fails_its_certificate_leaves_the_cone_unreduced`, and the
random-graph test below, which also holds every worklist partition it builds to the certificate's twin, `reference::stable`.

**A9 to A14 and A16, A17.**

- **A9** (worklist = sweeps): M (`Twin::Partition`, in a `shadow` build skipped above 2,500,000 states) and the test
  `reduce/partition.rs::the_worklist_partition_is_the_partition_of_repeated_sweeps` on random graphs.
  No verdict rests on it: the certificate above checks the partition the worklist returns,
  so a worklist that returned another stable partition would cost states, not soundness, and an
  unstable one falls back to the sweeps.
- **A10** (monotone inputs): an `S_a` action reads `T_v` only in the inputs and its fold
  (Lemma 5 (c)), and every input is monotone (Lemma 5 (d)); both are proved above and checked
  at run time on every split (`split_faults`, R). Theorem A8's proof reads the inputs only as
  part of the input bytes, through Lemma 6 and point 5, and does not use their monotonicity,
  so A8 holds with inputs, under its hypotheses, flat and nested as there. Monotonicity keeps
  `X` finite and small, and A15 uses it (case 4 and `s_cycles`). That a variable
  `monotone_vars` marks monotone changes finitely often is proved over a model of its write
  graph and of `each_successor` (`proofs/lean/RdraIsh/Monotone.lean`), in two steps:
  1. A step from a pre-state that meets `Pre` (a created row absent with the cells written on it at base, a
     deleted row present, each written cell in its domain, an assignment's source parameter
     bound to a slot of its entity, the clock below `int_max`) moves each cell
     of a variable that is not cyclic along an edge of that graph, or leaves it
     (`Monotone.lean::succ_covers`): each effect contributes its own edges, as the doc of
     `reduce/split.rs::write_graphs` lists them (a create from absent to present, a delete from present to
     deleted, which counts the entity's columns and owners cyclic, a write from base in the creating action and from any
     value elsewhere, a transition's arms, the clock up).
  2. A graph with no cycle but self-loops orders the values, and each change moves a cell
     forward in that order, so a cell changes finitely often
     (`Monotone.lean::monotone_finite_changes`; the order gives at most `|dom(v)| - 1` changes).

  That the guards give `Pre` at each step is read from the code, and the write-graph model is
  not joined to the action model of Lemma 5, so `ex_mono` stays a hypothesis there; an
  existence that only creates and deletes write, and that is no counter and no column or
  owner of a deleted entity, is monotone in the write-graph model
  (`Monotone.lean::existence_monotone`). The three properties the claim names of
  `monotone_vars` (a column cyclic when a delete resets it, owners cyclic though a delete keeps
  them, the starting values listed through the checked `narrow::id8`) are read from it.

  *Run-time certificate.* Every build checks both steps on what the reduction uses. For step
  2, `split_faults` holds the topological order `reduce/split.rs::acyclic` finds for each input's
  write graph to `reduce/split.rs::respects`: the order names each value once and every edge but a
  self-loop goes forward in it, which no graph with a cycle allows (`Clause::Order`). For
  step 1, `reduce/hypotheses.rs::rise_faults` walks every rise edge of the explored run of `X`, not
  the representatives' alone, and checks that each raw input byte the rise changes moves
  along an edge of that input's write graph in the cone (`Extended::input_graphs`, built by
  `write_graphs`, the graph `monotone_vars` tests): the conclusion of `succ_covers` on each
  step the run takes, whatever the guards give (`Hypothesis::Monotone`). A fault of either
  decides the cone unreduced, with a warning; a debug or `shadow` build panics. What the
  certificate does not cover: `Pre` itself; the bits, which have no write graph; silent
  steps, which write no input (Lemma 5 (a)); an unobserved `S`, which is never explored; an
  `X` whose classes are read off the symbolic engine's set (A30), whose rises are not walked; and
  `s_cycles`, which reads `monotone_vars` of `X` without the witness (A15).
- **A11** (folds): a folded guard is a function of its bit, the fact `exact` of Lemma 6, which
  step (a) derives from a reading of `fold_of` and `Fold::holds`, and which the `Twin::FoldHolds`
  twin checks against its reference. Four Kani harnesses (`reduce/fold.rs::proofs`) prove it
  for their folds, a node fold among them, at small bounds. Lemma 6's proof uses it in steps 6 and 9, for a fold with
  a bit of its own; groups of folds sharing a bit and node folds are argued in the parts it does
  not model. So A8 holds with folds, under its hypotheses, flat and nested as there. A count that reads `T` is never
  node-folded (counting-rules.md): `reduce/fold.rs::as_node` makes a node only of an existential (or an
  And/Or of them), and `strip_links` returns `None` on a `Pred::Count` in its body.
- **A12** (counters on `T`): `split_at` seeds `T_v` with every counter, and `monotone_vars` marks
  counters cyclic, so no counter is an input. P-full by reading. R: `split_faults` reports a counted mark in `S` or among the
  inputs, or written outside `T_a` (`Clause::Counter`, A3). U:
  `core/tests/reduce.rs::a_counted_mark_is_not_monotone_without_its_handler`. M: Lean,
  `proofs/lean/RdraIsh/Split.lean::no_counter_input` (every input is monotone, so a counter that
  `monotone_vars` marks non-monotone is none).
- **A13** (one reduction for both engines): `reduced_with` rejects an identity quotient
  (`Classified::Nothing`, `Reduction::shrinks`), and, under `Caps::cell_budget`, a reduction
  past `TLA_CELL_BUDGET` (530,000 cells, `Reduction::tla_cells`); the one `Reduction` value
  feeds the native checker and the TLA+ printer. `Caps::cell_budget` is on for every run that
  prints a module (`export`, `verify -o`, `--with-tlc`) and off for a `verify` that prints
  none, so no reduction TLC reads passes the budget. Past the budget, a split with inputs or folds is tried again without inputs
  (`reduce/mod.rs::TransitionSystem::reduced_in` on `Unreduced::OverBudgetWithInputs`), and the
  partition stops building a quotient once its classes times the observed variables pass the
  budget (`Classified::TooLarge` in `reduce/partition.rs`, and on the symbolic route of A30 as
  soon as a round has that many blocks, before it can tell an identity, which the explicit route tests first). True by construction; the
  rejection past the budget is read from the code:
the tests count one cone's cells and keep a cone below the budget, and none makes
`reduced_with` reject one past it.
- **A14** (dropped checks have their own cones): by Lemma 5e a target's own check reads only `T_v ∪
  obs`, an `after` target's steps are kept and so in `T_a`, and a property's fair actions are kept. So
  `drop_unreadable_checks` drops only checks that ride along in the cone system and are not its
  targets; each has its own target and cone. `Covered::covers` requires the covered checks to be in the
  covering module, so a dropped check is never covered by a cone that dropped it. P-full by reading;
  R: Lemma 5e is checked at run time on every split (`split_faults`); no test targets the drop
  itself.
- **A16** (lifted traces): `reduce/lift.rs::TransitionSystem::lift` replaces each class move by the
  silent path (B2) promises, recursively through nested reductions, and the violation is re-read on
  the lifted last state (`LiftFault` when it no longer violates). Every lifted step, a `T` step and
  an `S` step alike, is checked against the unreduced cone's moves in every build (`is_move` over
  `plain_moves`), and a step that is not one is a `ReplayError`, reported as a fault, not a
  counterexample, except in the lift of a lasso from the `WF_vars(Next)` run on a reduced cone,
  where it makes the candidate spurious (`Spurious::Fails`, A15) (test `core/tests/reduce.rs::a_lifted_step_that_is_no_move_of_the_cone_is_a_replay_error`).
  `lift`'s look-ups are checked too: an extended sub-lifecycle that does not rebuild to the one the reduction made is `Rebuilt`; a start with no class, or whose class holds no initial `S`
  state, or whose concrete `S` path up to `H` starts elsewhere, is `ReplayError::NotInitial`
  (test `core/tests/reduce.rs::a_lift_from_no_initial_state_is_a_replay_error`, a start with no class); a `T`
  step's rise or a class move's target that the extended sub-lifecycle lacks is `NoMove`, and so
  is an `S` step of the extended sub-lifecycle whose action has no counterpart in the cone, or a folded or merged `S` step none of whose
  cone variants reaches the same state; an
  inner lift that returns the wrong number of groups is `Length`. A class move with no silent
  path behind it is `NoMove` too: `reduce/partition.rs::Succ::shortest_path` returns `None` (test
  `core/tests/reduce.rs::a_class_move_with_no_s_path_is_a_replay_error`, which forges a move
  back to the class just left). The lifted start state is built from the run's initial state
  and an initial `S` state of its class, and `lift` checks it against the unreduced cone's
  initial states in every build (`vouch.rs::lifted_start`); one that is not one is
  `ReplayError::NotInitial`. What still panics on the lift's way, `lift_stop`'s `expect`s among it, is
  listed with the reason each holds in the
  [claims inventory](./claims.md#panics-left-on-a-lifts-way).
- **A17** (the cache): the cached quotient is keyed by the extended system, the caps, and the group;
  `Twin::CacheHit` recomputes every hit in a `shadow` build. M. D:
  `core/reduce/cache.rs::an_equal_sub_lifecycle_takes_the_stored_quotient` and
  `core/tests/reduce.rs::reduced_cones_through_a_shared_cache_are_fresh_ones`. U:
  `core/reduce/cache.rs::a_sub_lifecycle_that_differs_in_one_input_computes_its_own`.

### The partition read off the symbolic set

<!-- derived-from ../design/symbolic-engine.md#stage-3-the-partition -->
<!-- constrained-by #the-reduction-by-an-independent-sub-lifecycle -->

**A30.** With the symbolic engine on (it is off under `RDRA_ISH_SYMBOLIC=0`, and `X` then
runs explicitly under the run's caps, as it does when the run's state cap is at most the
first cap below), `Classes::of` runs `X` explicitly under a state cap of `S_SYMBOLIC_STATES`
(50,000 states, `RDRA_ISH_SYMBOLIC_PARTITION_ABOVE` moves it). An `X` within the cap is
partitioned from its run as above. An `X` that reaches the cap goes to the symbolic engine
(`reduce/partition/symbolic.rs::Classes::symbolic`) under a cost guard
(`symbolic::s_partition_within`): the engine's own, and, on a set of at most
states explicit BFS can finish (`symbolic/fit.rs::Room::fits`, with the moves read off the set), the refinement's, which stops once its map stores,
counted over every round and compaction, have made more than one node per two states and
50,000 more (`symbolic/partition/mod.rs::refine_within`, `Stop::Cost`). The refinement also stops once those nodes, 2 units each, spend what the engine left of the work budget of `X` (`Stop::Work`), a limit as the engine's own. When the engine
finishes `X` and the refinement finishes, its classes are read off the engine's set
(`reduce/partition/symbolic.rs::Classes::of_symbolic`). An `X` the guard stops (`NoPartition::Cost`) runs explicitly under the caps where explicit BFS can finish it
(`targets.rs::guard_capped`: a state cap of the cost cap `symbolic/fit.rs::cost_cap()` (8,000,000) or `Room::most_states`, whichever is less, and half the command's room): a run that ends is partitioned from, and one those caps stop
(`ComponentRun::past_room`) takes the route again without the guard; a run that stops at the run's own `--max-states` is the run's own. An `X` the route gives up on for another
reason, other than the two of the next sentence (among them a limit of the engine or the
refinement, or a store that stops at its node cap while the loop marks are read, below, on a set of at most
`MOST_STATES` states, and a refusal of the run's memory pool), runs again explicitly under the
run's own caps. The rule reads counts alone, so it takes the same route on every machine, in
a pool of the same room. An `X` the engine or the refinement gives up on at a limit, or whose loop marks' store stops at its
node cap, after its set passed `MOST_STATES` states (unless the caps let `S` run up to `H`, `Caps::s_up_to_h`,
A22: that `X` runs explicitly, since its run up to `H` may end), or whose set passes the
run's state cap, reduces nothing, as its explicit run would stop there; an `X` the engine
finishes past `MOST_STATES` states within the state cap takes the route. On the explicit route the
partition is `TooLarge` once its classes times the observed variables pass `TLA_CELL_BUDGET`,
unless it is the identity on an `X` no inner reduction shrank (on a run of `S` up to `H`, only when every orbit is one state), which is `Nothing` first
(`reduce/partition.rs::draft`); the symbolic route stops as `TooLarge` as soon as a round has
more blocks than that budget allows, before it can tell an identity. `Nothing` ends the attempt,
where `TooLarge` has the split without inputs tried when the split had inputs or folds (A13).

*Statement.* The blocks the symbolic route computes are the explicit route's.

*Proof sketch.* The refinement (`symbolic/partition/`) computes signature refinement over map
diagrams on the engine's levels. It starts from the labels (each row's projection onto `obs`
and the inputs, numbered), and each round numbers anew each distinct triple of a row's block,
`W(s)`, the blocks other than its own it enters by a silent move after a silent path inside its
block, and `R(s)`, the blocks it enters by one rise. The rounds stop at the first round that
splits no block. A partition no round splits refines the labels and is divergence-blind
stuttering stable under the silent moves and strongly stable under the rises, (B1) to (B3); a
round separates only states that every stable partition refining the labels also separates, so
the result is the coarsest such partition. That partition is unique, so it is the explicit
route's, whose worklist computes the same definition (A9). The set is the one the engine learns for
N21 ([native.md](./native.md#cones-decided-from-a-symbolic-set)). ∎ Not derived: that the code
of a round computes `W` and `R` from the learned relations, and that the set is `X`'s reachable set:
this route runs no certificate of it (`symbolic/certify.rs::certify` runs only on a cone's set: where the engine decides a cone, and in a `shadow` build beside a cone's explicit run). The `shadow` twin
`symbolic_partition` runs where `Classes::of` reads the classes off an explicit run of `X` of
at most 2,500,000 states (an `X` within the first cap, one the route gave up on, and every
`X` with the engine off): it refines the engine's set of that `X` too, without the guard, and
holds the result to the explicit one: the same blocks, and the same `init`, class moves,
rises and loop marks once each symbolic class is mapped to the explicit class of its block.
Where the route itself gives the classes there is no complete explicit run, and the twin
compares nothing. There, a test or `shadow` build holds each call of the two readers that have a
reference, `SymPartition::moves` (the class moves) and `SymPartition::cycle_blocks` (the
loop marks), to that reference in `symbolic/partition/reference.rs` (twins
`symbolic_class_moves` and `symbolic_loop_marks`). The references run on copies of the store
that the run's meter does not count
(`symbolic/partition/reference.rs::tests::the_references_charge_nothing_to_the_runs_meter`),
and a loop-mark reference whose copy stops at its node cap passes unchecked.

What differs from the explicit route: the classes are numbered in the order of each block's
least row in the engine's level order, that row is the representative, and class moves are
listed in the order the engine learned them. So the TLA+ class tables and a lifted trace may
differ from the explicit route's, and the reduced cone's count does not, except where the partition is
an identity past the cell budget (`Nothing` on the explicit route, `TooLarge` here, above):
there the two routes can differ in whether the cone is reduced. A lift reaches a
class's `S` path through an explicit run of `X`, which maps each class to its block through
the representative, a reachable state of `X`.

*Run-time checks.* A rise of a representative that enters two classes under the same inputs
decides the cone unreduced (`Classified::Untrusted`). The loop marks are read after the
refinement has returned, and reading them makes maps in the partition's store and memos
beside it, which are charged to the run's pool (`Part::Partition` and `Part::Marks`, N23), and
reading the class moves walks the store and fills `of_symbolic`'s tables, which are
charged too (`Part::Classes`); a refusal there stops the route at once. Once the marks are read,
`of_symbolic` asks `SymPartition::stopped`: a store past its node cap, or a map or a memo the
pool refused, stops the route as the same stop of the refinement would, so no mark read after
a stop is used (`symbolic/tests.rs::the_loop_marks_stop_when_the_pool_refuses_their_maps`,
`::the_loop_marks_stop_when_the_pool_refuses_their_memos`;
`::the_partition_stops_at_its_cost_guard` for the refinement's guard). The stability of the result is the last
round of the refinement, which is the same code that refined, so it is not an independent
check. The checks that read the explicit run's edges, `certificate::stable`, `rise_faults`, `loop_faults` and the
Lean-checked partition checker, do not run on this route, and neither does the set's certificate
(`symbolic/certify.rs::certify`) (row A30's open gap).

---

## `WF_vars(Next)` on a reduced cone

<!-- derived-from ../design/cone-soundness.md#wf_varsnext-on-a-reduced-cone -->
<!-- derived-from ../formal-verification.md#wf_varsnext-on-a-reduced-cone -->

**Definition 5 (classes that can loop).** `Reduction::can_loop(c)` is the mark `reduce/partition.rs::divergence`
computes, or `Classes::unobserved` when `obs = ∅`:

1. the silent edges of `X_n` between two different states of block `c` contain a cycle (a depth-first
   search over in-block edges with `x ≠ y`; a cycle exists iff the search meets a back edge);
2. a state of `c` holds an inner class that can loop;
3. a silent orbit self-edge (a run of `S` up to `H`) starts in `c`;
4. `obs = ∅` and some non-input variable of `X` is not monotone (`s_cycles`).

When every non-input variable of `X` is monotone, no class is marked (`of_graph`, `s_cycles` false).
On the symbolic route of A30, `of_symbolic` reads the same marks off the engine's set: case 1 from
`SymPartition::cycle_blocks`, case 2 from `SymPartition::blocks_where` on the inner classes that
can loop, and none when `s_cycles` is false; case 3 does not arise there, since that route
runs no `S` up to `H`.

**The run.** `explore/liveness.rs::ComponentRun::decide_liveness_reduced` searches `R`'s explored graph
with `StopRule::Looping`: a state may stop when no fair instance is enabled and either no move leaves it
or its class can loop. `symbolic/liveness.rs` decides the same run on the engine's set of `R`
(`Stops::Looping`), by the criterion [N24](./native.md#cones-decided-from-a-symbolic-set) proves
for any stop rule.

**Theorem A15.** Assume Theorem A8's hypotheses, that `X` and `R` have finitely many reachable
states, and that every block whose silent edges between two different states contain a cycle
from a reachable state can loop (case 1 of Definition 5). If the run finds no counterexample
and `R`'s graph is complete, or the run read the certified set of `R`, then `C ⊨ P` under `WfNext`. The steps below name their Lean
theorems in `Fairness.lean` (`a15`, `a15_image`).

*Proof.* Suppose `σ` is a behavior of `C` that satisfies `Fair_P ∧ WF_vars(Next)`, has a state where
`trig_b ∧ cause_b` holds, and never meets `goal_b` from there. Map each state to its `~`-image. By
points 2, 3, 5 of Theorem A8 each step of `σ` is a step of `R` or leaves the image unchanged, so the image
is a path of `R`'s graph from an initial state, and it agrees with `σ` on `T_v ∪ obs`, hence on the
trigger, the cause, the goal, and the enabledness of every fair instance (fair actions are `T_a`
actions, Lemma 5e). A `T_a` step is the same step on both sides, so a fair instance is taken in `σ` iff
its image is taken. The Lean proof uses the two directions it needs: one taken in `σ` is taken
by its image (`image_step`, `t_step_img`, `takes_fwd`), and one enabled at an image state is
enabled in `σ` (`enabled_back`).

- *The image changes infinitely often.* From some point it stays in one strongly connected component
  `K` of the goal-free subgraph and uses only its edges. A fair instance is taken infinitely often in
  `σ`, hence labels an edge of `K`, or is disabled infinitely often, hence disabled at some state of
  `K`. `K` has an edge, so it admits a fair cycle, which the search finds (the lasso of a fair
  behaviour on a finite system, `Behaviour.lean::lasso_of_behaviour`; the search's verdict,
  `Search.lean::a15_search`).
- *The image changes finitely often, `σ` infinitely often.* From some point `T_v` is fixed at `t`, the
  block is fixed at `c`, and every state-changing step of `σ` is an `S_a` step inside `c`. `obs` is
  constant on `c` (B1), so each fair instance's enabledness is constant from that point; one that is
  enabled would be taken (`Fair_P`) and change `T_v`, so all are disabled. It remains to show that
  `c` can loop. (i) If infinitely many steps change the state of `X_n` (by Lemma 6, via the inner
  canonical form), they form an infinite walk inside `c` in a finite graph whose edges join different
  states, so they contain a cycle: case 1 (`Fairness.lean::silentCycle_of_divergence`; or case 3 when the run
  of `S` was up to `H` and the walk closes on an orbit, which the Lean proof does not model). (ii) Otherwise, from some point every step changes only the inner sub-lifecycle,
  and the same argument one level down gives case 2. (iii) If `obs = ∅`, `X` is not explored; an
  infinite path of silent steps changes some non-input variable infinitely often. Each change of a
  variable `v` is an edge of `v`'s write graph (every effect contributes its edges to
  `monotone_vars`), and a variable whose graph is acyclic changes at most `|dom(v)| - 1` times per slot,
  so `v` is not monotone: case 4. The same fact justifies leaving every class unmarked when
  `s_cycles` is false. So `(t, ρ)` may stop.
- *`σ` stays at `(t, s)` forever.* `WF_vars(Next)` says no step leaves `(t, s)` in `C`. A `T_a` move of
  `R` from `(t, ρ)` reads only `T_v ∪ obs` and would leave `(t, s)` too (point 2 or 5). A class move into
  `c' ≠ c` would, by (B2) and Lemma 6, be matched by a silent path from `x(t, s)` into `c'`, whose
  first state-changing edge leaves `(t, s)`. So no move leaves `(t, ρ)`, and it may stop
  (`Fairness.lean::moves_back`).

In every case a triggered image state reaches a fair end through goal-free states, which is a
counterexample of the run. ∎

The proof does not use that the mark is tight; extra marks only add stops, so extra candidates.

**Candidates.** A counterexample of the run is lifted (`reduce/lift.rs::lift_stop`, `::lift_cycle`) to `C`,
replayed there (`replay_lasso`), checked to fail `P` (`explain_property`) and to pass `unfair_loop` under
`WfNext`; a lifted lasso that is no run of the semantic reference (`ReplayError::Reference`), or a
search that fails its certificate, is a tool error (`ReducedVerdict::Fault`); otherwise it is `ReducedVerdict::Spurious` and `cli/src/verify/native.rs::native_property_after` runs
`Cone_P_Full` and `Cone_P_WF` on `C`. `lift_cycle` gives up after `MAX_COPIES` (4,096) copies of the loop (`Spurious::Unclosed`),
and `lift_stop` when its walk of S steps from the stop's concrete state passes `MAX_WALK` (2^18) states or ends with neither a state
without a move nor a cycle (`Spurious::NoLoop`); both also yield `Spurious`, as does a lift that fails its own step checks (`Spurious::Fails`) or
finds no S path behind a class move (`Succ::shortest_path` returns `None`). A printed
counterexample of this run is therefore a lasso of
`C` that the checker certified. Whether it is a counterexample of `T` is Theorem A5.2 (needs `W` exact).

*Evidence.* P-full for a flat reduction, relative to Theorem A8's hypotheses (each with how
the code meets it, under Theorem A8 and Lemma 6), finitely many reachable states of `X` and `R`,
and case 1 of Definition 5 for every block with a silent cycle (R, below). P-sketch for a
nested reduction or one run up to `H`: (i) reads Lemma 6 through the inner canonical form, and (ii), with cases 2
and 3 of Definition 5, applies "the same argument one level down", which is not written.
P-sketch also for case 4 (`obs = ∅`): the proof's (iii) is the step-by-step argument of A10
for `monotone_vars`, but the code's `R` there has one class for all input bytes, and its
reading as the reduced cone of the partition by input bytes is not written (below). M: `proofs/lean/RdraIsh/Fairness.lean::a15` proves the theorem in Lean for the
flat case, from Lemma 5 (a)(b), Lemma 6 both ways, the shape of `X` and (B1)–(B3) as
hypotheses (as `Reduction.lean::a8_dbsb` does), finitely many reachable states of `X` and `R`, and the
hypothesis that every block whose silent edges between different states contain a cycle can
loop (case 1 of Definition 5). The run's verdict is read as "no lasso of `R` that satisfies
`Fair_P` and stops only where no move leaves or the class can loop violates `P`", and
`Search.lean::a15_search` takes instead the verdict of the search over components itself: N9,
proved in `Search.lean` (`accepts_iff_lasso`), makes the two the same.
Cases 2 and 3 of Definition 5 and the proof's (ii) belong to the nested case, which is not
modelled. The proof's (iii) is proved: a cell whose steps follow an acyclic graph changes
finitely often along every behaviour
(`proofs/lean/RdraIsh/Monotone.lean::finite_changes_of_behaviour`), and when every cell of `S`
follows one along the silent edges, no block of any partition has a silent cycle, so `a15`
holds with no class marked, which is case 4 with `s_cycles` false (`Monotone.lean::no_silentCycle`,
`Monotone.lean::a15_monotone`). The code's unobserved `S` is one class for all input bytes,
which is not (B1); the reading of its `R` as the reduced cone of the partition by input bytes
is not written.
`proofs/lean/RdraIsh/FairnessExample.lean::ExampleFair.eventually_flag` discharges every hypothesis on a cone whose one block holds a
silent cycle. R: every build checks that hypothesis, case 1, on each explored run of `X`
(`reduce/hypotheses.rs::loop_faults`): it peels the silent edges between different states
inside the unmarked classes, and a state left over lies on or after a cycle of its class. The
marks it checks are `divergence`'s, or all false when `s_cycles` says nothing loops. It does not
run on the symbolic route of A30, whose marks are `SymPartition::cycle_blocks`' and
`blocks_where`'s (Definition 5); a test or `shadow` build holds `cycle_blocks` to its
reference there. On a fault
the cone is decided unreduced, with a warning; a debug or `shadow` build panics. On a flat `X`
not run up to `H` this is case 1 literally; otherwise the check reads the stored graph, and
cases 2 and 3 stay argued. An unobserved `S` is not explored in a release build. There,
`s_cycles` is checked only in a test build, on a plain run of `X` under the test's own caps; a
run past them is skipped (`reduce/partition.rs::unobserved_loops`).
`reduce/hypotheses.rs::tests::a_planted_loop_mark_fails_its_check` and
`::a_planted_fault_makes_a_reduced_cone_decide_unreduced` (main only; a back edge that marks nothing, and `s_cycles` false) plant the fault. R also: lift, replay, and fairness check of each candidate. D: corpus cases `cone_reduced_class_loops`, `cone_reduced_inner_class_loops`,
`cone_reduced_loop_fair_enabled`, `cone_reduced_loop_unreached`, `cone_reduced_no_loop_capped`;
`cli/tests/engine_corpus.rs::a_reduced_wf_next_run_decides_what_the_unreduced_one_decides`. U:
`reduce/partition.rs::an_unobserved_sub_lifecycle_can_loop_unless_every_var_only_rises`.

---

## Instance symmetry

<!-- derived-from ../design/instance-symmetry.md#the-group -->
<!-- derived-from ../design/instance-symmetry.md#the-canonical-form -->
<!-- derived-from ../design/instance-symmetry.md#soundness-per-check -->
<!-- derived-from ../design/instance-symmetry.md#counterexamples -->
<!-- derived-from ../design/instance-symmetry.md#composition-with-74 -->
<!-- derived-from ../formal-verification.md#instance-symmetry -->

**Definition 6 (the group).** `explore/symmetry/mod.rs::Group::of` partitions the entities of a system
into classes (an owner with `Start::Identity` couples a child with its parent when the two have the same slot count; `now` is in none) and
leaves a class out when `explore/symmetry/breaks.rs::scan` finds a `Rule` against one of its entities,
or the class belongs to a block of classes naming each other's rows that has more joint
arrangements than `JOINT_CAP` (5,040) (`Group::cap_joint_blocks`, `Rule::JointTooLarge`; a cost
cap, not a soundness condition), or the system is reduced and `Reduction::fixed_why` names it (`Rule::Reduced`); for a run of `S` up to
`H`, `Group::fixing` builds the group the same way and leaves out the classes `Extended::fixed_why` names (`Rule::Observed`). For a state `s`, `G_s` is the product over the
remaining classes of the permutations of the slots that are not absent in `s` (for a coupled class, not
absent in either entity). `g ∈ G_s` acts by `Group::apply`: a slot's variables move with the slot, and
an owner value on a non-absent row is relabelled by the parent's permutation (`Group::relabel`); an owner
on an absent row keeps its value. A guard's `Term::Index(p)` is the slot of parameter `p`, and `g` maps a
binding `p` to `g(p)`.

**Hypotheses.**

- (G1) A term naming a row (`Term::Index`, an owner) is compared only by `=` or `≠`, and only with a term
  naming a row of the same class, or an optional owner with `null`. Scan rules `OrderedId`,
  `IdAgainstLiteral`, `MixedIds`.
- (G2) An effect writes an owner only from a parameter of the parent's class or `null`, and a `Choose`
  on an owner ranges over every row; the scan leaves a class out for any `Transition` on an owner. Rules `OwnerLiteral`, `MixedIds`, `OwnerChoice`.
- (G3) `I` is closed under every `G_s`. D4 makes `I` a product in which every `Start::Any` variable takes
  every value of its domain and created entities start absent; rule `PinnedStart` leaves out a class
  whose start pins a slot (an identity start between unequal counts, a pre-existing row whose owner
  starts at a row).
- (G4) No step leaves a mandatory owner at its base value on a non-absent row. Rule `UnlinkedCreate`.
- (G5) A deleted row keeps its owners (D8, A19 below), in the native checker, z3, and the TLA+
  export, so `apply` relabels them with the parent's rows.
- (G6) No predicate reads the owner of an absent row. Rule `AbsentOwner`: the scan leaves the parent's class out when a guard reads, in the state before the step, an
  owner on a `New` parameter, the row the step creates (`explore/symmetry/breaks.rs`, `absent_owners`). The scan
  applies that rule to action guards only. Within a guard it is the one way to reach an absent
  row: `Forall`, `Exists` and `Count` range over present slots, `Existing`, `Parent` and
  `Triggered` bind present slots, and `Earlier` binds a slot by its run mark, which only a
  present or deleted row holds. The predicates outside guards (invariants, `after` assertions,
  properties, `can_reach` goals) need no rule: every read of them that a verdict depends on is
  gated by presence, whatever the predicate reads. An invariant binds present slots
  (`expr.rs::TransitionSystem::find_violation`) and quantifies over present slots; an `after`
  assertion reads the state after its step, where each parameter's row is present (created
  by the step or present before it) or deleted; a property's trigger is
  `present ∧ link` (`lasso.rs::TransitionSystem::triggers`), its other reads are taken where
  the trigger holds or, for the second state of a step, where the bound rows are present
  (`step_breaks`), and the goal of `eventually` and `leads_to` counts only on states after a
  trigger, where a row present then is present or deleted, since a slot never becomes absent
  again; `can_reach` reads its link and goal only where the bound rows are present
  (`reach.rs`). An owner on a present or deleted row is one `apply` relabels (G5), so these
  reads take the same value on `s` and `g(s)`. Over the slot model this is
  `proofs/lean/RdraIsh/SymCheck.lean::SymAct.Fits.check_inv`: a predicate outside guards that
  is well typed and meets (G1) keeps its value under every `g ∈ G_s` at any two states in
  which every row it reads is not absent. The certificate check decides `WF` and (G1) of each
  such predicate of the samples and the corpus that the syntax has a form for (not one that reads an existence as a slot term, as a presence goal does, A18); the gates themselves are read from the code. A goal is still *evaluated* on a slot whatever
  its existence (native.md, "The goal on absent rows"), but that value reaches no verdict
  unless the rows were present at the trigger. Test:
  `explore/symmetry/g6.rs::reads_outside_guards_meet_no_absent_owner`, on a model of shops and
  orders at 2 instances that reads the order's owner through a cross `forbidden` with
  `.along`, an `at_most` invariant, and `leads_to`, `eventually`, `can_reach`, `stable` and `precedes` with `.along`, and reads the order of `Pay` and of `Drop` in two `after` assertions: each gated read is the same on every
  reachable state of the plain run and its canonical form, the `eventually` and `leads_to`
  verdicts and the safety findings of the plain run and the run up to symmetry agree, and a
  goal given a read of an order's key by hand differs on rows never created and changes none
  of them.

Two facts of the builder enter the theorem besides (G1)–(G6), and the scan checks neither: every
`New` parameter is created by its action (`build/actions.rs`), and every `Earlier` parameter carries
the run-mark conjunct `mark = k` of `run_marks`, with `k ≥ 1` and the mark's base `none`.
`restrict_to` keeps both. A run-mark guard is a plain read (`cone.rs::plain_reads`), so its mark is
in the cone of every action the cone keeps, and a `New` parameter stays only with its existence, and
so with its `Create`. Some `Earlier { step: 0 }` parameters of the extended sub-lifecycle (`reduce/extended.rs`)
carry no such conjunct (a stub parameter `bind_stub_params` rebinds, a linked fold's row, a
bit's rise); they bind entities that `H` leaves out (A22).

Let `W` be the states in which every absent row holds the base value of each of its variables, its
owners among them. `W` holds the initial states, since a created row starts absent at its base
values. It is closed under steps, since a step writes only rows that are present or deleted after
it. It is closed under every `G_s`, since `apply` keeps an absent row's values. So it holds every
image `g(s)` of a reachable `s`, which is what the quotient stores.

**Theorem A18.** Under (G1)–(G6) and the two facts of the builder, for every `s ∈ W`, every
`g ∈ G_s`, and every step `s →_{a,p} t`: `g(s) →_{a,g(p)} g(t)` is a step and `g ∈ G_t`. Hence
`≈ = {(s, g(s)) : g ∈ G_s}` is an equivalence and a bisimulation on `W`, and a breadth-first search
that stores one member of each `≈`-class reaches exactly the classes of `Reach(T)` (or of the cone it
runs on), each at its least depth.

**The hypotheses as the proof reads them.** The proof reads (G1)–(G4) and (G6) as conditions on
the syntax of guards and effects, in the form `explore/symmetry/breaks.rs::scan` checks them, and
the Lean model `proofs/lean/RdraIsh/SymActions.lean` states them in that form (`Hyp`):

- (G1) as above, and a term naming rows of a class that moves appears in no `In` (rule `OrderedId`).
- (G2) as above, and a data column is not written from the slot of a parameter whose class moves
  (rule `MixedIds`).
- (G3): an identity start couples its child's class with its parent's (or neither moves), and the owner of a
  pre-existing row that starts at its base names no row. That `I` is closed under every `G_s` is
  then step 2 of the proof.
- (G4): a creation writes every owner of the created row whose base names a row.
- (G6): no guard reads, in the state before the step, an owner on a `New` parameter whose
  parent's class moves. The scan leaves the parent's class out when a guard makes such a read.
  The Lean model's `G6` is stronger: it forbids every such read, whatever the parent's class.

(G1)–(G4) constrain only terms and effects naming rows of a class that moves, so they hold of a
class the scan leaves out. The Lean model's `G6` does not mention the group. A guard that reads
the pre-state owner of a `New` row whose parent's class does not move is outside the Lean model,
and step 4 covers it on paper. Two more hypotheses enter. `WF`: a term reads, and an effect
writes, a column or an owner on a row of its own entity, and every parameter it names exists.
That the builder's typing gives `WF` is read from the code; every build checks `WF` and
`Built` (`build/syntax.rs::TransitionSystem::slot_syntax_faults`), and on every system
the models of `core/tests/certify.rs::systems` build (the ones above and oidc-auth,
api-contract and incremental-order) a checker proved sound in Lean decides `WF`,
`Built` and `Hyp`, with the classes `Group::of` lets move
(`proofs/lean/RdraIsh/SyntaxCheck.lean::SymAct.Fits.check_sound`, `scripts/check-lean-syntax.sh`
in CI's `formal-verify`), on the whole system and on every cone of it a run reads, each with
its own group. No such system has the guard read step 4 covers. Every group is also checked
once, in every build, against (G1)–(G4) and (G6) as stated here
(`explore/symmetry/spec.rs::faults`, written from this list and sharing no code with the
scan): a debug or `shadow` build stops at a fault, and a release build lets no class move. `Built`: the two
facts of the builder above. (G5) is the
semantics of a delete: it resets the row's columns, not its run marks, and keeps its owners.

Outside `W` the commutation can fail. Take an absent row whose optional owner names a row, and a
step that creates the row without writing that owner, which (G4) allows for an owner whose base is
`null`. `apply` keeps the value on the absent row, so the step from `g(s)` leaves it, while `g(t)`
relabels it (`proofs/lean/RdraIsh/SymActionsExample.lean::off_W_counterexample`).

*Proof.* Each step names the theorem of `proofs/lean/RdraIsh/SymActions.lean` that proves it over
the slot model, where (G1)–(G6), `WF` and `Built` are the hypotheses above; steps 6 and 7 use
`proofs/lean/RdraIsh/Symmetry.lean`.

1. *The group* (`SymActions.lean::act_mul`, `SymActions.lean::mem_act`,
   `SymActions.lean::mem_step`). The model's `act` is `Group::apply`: on eight sampled pairs
   of a state and a permutation per system and cone of the samples and the corpus, the
   certificate check holds `apply`'s image to `act` byte by byte through the state's layout
   (`SymCheck.lean::SymAct.act_tie`). `apply` composes: `(gh)(s) = g(h(s))`. A `g ∈ G_s` fixes the absent
   slots of `s` and maps present and deleted slots to slots of the same existence, so `g(s)` has
   the absent set of `s` and `G_{g(s)} = G_s`. Absent slots of `t` are absent in `s`, since a slot
   leaves `absent` only, so `g` fixes them and `g ∈ G_t`. So `≈` is reflexive (the identity),
   symmetric (`g⁻¹ ∈ G_s = G_{g(s)}`), and transitive (for `g ∈ G_s` and `h ∈ G_{g(s)} = G_s`,
   `hg ∈ G_s`).
2. *The set `W`* (`W_init`, `SymActions.lean::W_step`,
   `SymActions.lean::W_act`, `SymActions.lean::init_act`). An initial state is in `W`: a created
   entity starts absent at its base values. A step keeps `W`: it writes only rows its
   parameters bind, and by `Built` (step 3) each is present or deleted after the step. `apply` keeps an
   absent row's values, since it fixes the slot and relabels an owner only on a row that is not
   absent, so `W` is closed under every `G_s`. By (G3), `I` is closed under every `G_s`: D4 gives
   every `Start::Any` variable every value of its domain, an identity start moves the child's slot
   with the parent's, and a pre-existing row's owner at its base names no row, which relabelling
   leaves as it is.
3. *Bindings* (part of `SymActions.lean::step_comm`). `New` takes the lowest absent slot, which `g`
   fixes; `Existing`, `Parent`, and `Triggered` admit a present slot, `Earlier` a slot by its run
   mark, and `g` preserves presence and moves marks with their slots. In `W` an absent row holds the
   base mark, which no run-mark conjunct accepts (`Built`). So every bound row other than a `New`
   one is present or deleted in `s`, and a `New` row is created (`Built`), so every bound row is
   present or deleted in `t`. So `g(p)` binds `a` at `g(s)` exactly when `p` binds it at `s`.
4. *Predicates* (`SymActions.lean::eval_mv`). A column or mark of slot `i` in `s` is the same value
   at slot `g(i)` in `g(s)`. By (G1) a row id is compared only by `=`/`≠` with a row id of its
   class, which a bijection preserves, or an optional owner with `null`, which relabelling
   preserves, and appears in no `In`. An owner read on a non-absent row is relabelled consistently
   with the row ids it is compared with (G5 for deleted rows). The other bound rows are not
   absent (step 3), and `Forall`, `Exists`, and `Count` range over the present slots, a set `g`
   permutes. The one read of an absent row's owner is the pre-state owner of a `New` row, which
   (G6) allows only when the parent's class does not move. That row is absent, so in `s ∈ W` it
   holds the owner's base, and `g` fixes its slot and keeps its values, so `g(s)` reads the same
   base. As a row id of a class that does not move, it may be compared with any term that
   names no row of a class that moves (G1), and the rest of this step gives such a term the same
   value at `(g(s), g(t), g(p))` as at `(s, t, p)`. So the comparison is unchanged. This case is paper only: the Lean model's `G6`
   excludes it. So every guard of `a` has the same value at `(s, t, p)` and
   `(g(s), g(t), g(p))`.
5. *Effects* (`SymActions.lean::post_comm`). For `s ∈ W`, the successor of `g(s)` under `g(p)` is
   `g` of the successor of `s` under `p`, location by location: a literal write is unchanged; a
   data column is written only from a literal or from the slot of a parameter whose class does not
   move (G2), which `g` fixes; an owner written from a parameter's slot is relabelled with that slot
   (G2); a create or delete moves with its slot, and a delete keeps the owners (G5); a `Choose` on
   an owner ranges over all rows (G2), so its set of forks is closed under `g`, the pick moving
   with `g`. An owner the step does not write on a row it creates holds its base value in `s ∈ W`,
   which (G4) makes `null` (unchanged by relabelling) or rules out.
6. *The step and the bisimulation* (`SymActions.lean::step_comm`, `SymActions.lean::symOn`,
   `Symmetry.lean::a18_dbsb`). Steps 3 to 5 give `g(s) →_{a,g(p)} g(t)`, and step 1 gives
   `g ∈ G_t`. The converse is the same statement for `g⁻¹ ∈ G_{g(s)}` at `g(s) ∈ W` (step 2). So
   `≈` maps each step from a state of `W` to one step and back. `symOn` packages steps 1, 2 and
   6 as a `SymOn` on `W`, whose `SymOn.toSym` is a `Sym` of the system restricted to `W`: its fields `step`
   and `mem_step` map each step forward, and `a18_dbsb` proves from them, with `inv`, that `≈`
   is a divergence-blind stuttering bisimulation of that system, which has `T`'s steps from
   every state of `W`.
7. *The quotient* (`Symmetry.lean::quotient_covers`, `Symmetry.lean::quotient_sound`,
   `SymActions.lean::SymOn.quotient_reach_iff`). Let the run store `can(t) = π(t)(t)`,
   `π(t) ∈ G_t`, for each initial state and each successor `t` of a stored state. By induction
   on reachability, every reachable `s` has an image `g(s)`, `g ∈ G_s`, that the run stores: for
   an initial `s`, `can(s)`; for a step `s → t` with `g(s)` stored, `g(s) → g(t)` is a step
   (step 6), the run stores `can(g(t)) = π(g(t))(g(t))`, and `π(g(t)) g ∈ G_t` (step 1). By the
   same induction on the run, every stored state is such an image of a reachable state: an
   initial one is `can(c)` of an initial `c`, and a successor is one by step 6 read backwards.
   (G3) makes each stored initial state an initial state itself, which the replay of a lifted
   counterexample needs (`PinnedStart`). Both hold on the system restricted
   to `W`, whose reachable states are `T`'s and whose stored states lie in `W` (step 2), and
   `SymOn.quotient_reach_iff` transfers them to `T`. *Depth* (`SymDepth.lean::Sym.quotient_depth`,
   `SymDepth.lean::SymAct.Sys.a18_depth`). By induction on `d`, the class of a state holds a
   state the quotient reaches in at most `d` steps exactly when it holds a state `T` reaches in
   at most `d` steps, since `≈` maps each step to one step in both directions
   (`SymDepth.lean::quotient_covers_in`, `SymDepth.lean::quotient_sound_in`); so a search that
   stores the quotient layer by layer stores each class first at its least depth. That
   `explore/bfs.rs` stores it so is read from the code. ∎

**Leaving a class out (A20).** Let `G'_s ⊆ G_s` be the group when the scan leaves out more
classes: the permutations of the slots not absent in `s` of the classes it keeps. `G'_s` is
closed under composition and inverse. `G'_{g(s)} = G'_s` for `g ∈ G'_s`, since `g` fixes the
same slots. A step keeps `g ∈ G'_t`, since the slots of the classes left out stay fixed and
step 1 of the proof keeps the rest. These are the hypotheses of
`proofs/lean/RdraIsh/Symmetry.lean::Sym.sub`. It gives a symmetry with the same commutation,
since every `g ∈ G'_s` is in `G_s`. Over the slot model, the hypotheses of A18 reach the same
end another way. Each of (G1)–(G4) in `Hyp` holds of a class that does not move, and `G6` does
not mention the group. So marking more classes as not moving keeps `Hyp`, and
`SymActions.lean::symOn` holds of the system with the smaller group. That `Hyp` keeps under
marking a class as not moving is `proofs/lean/RdraIsh/SymFix.lean::SymAct.Sys.hyp_fix`: `Hyp`
holds of the system with `moves` replaced by any choice that lets move only classes that
moved. So the scan can always leave a class out and lose only
reduction (**A20**, P-full). A *witness*
shows that a rule is needed. It is a model on which dropping the rule (`explore/symmetry/mod.rs::dropped`,
set per test or by `RDRA_ISH_DROP_RULE` in a `shadow` build) breaks the bisimulation or the
verdict, or fails a check the run makes in every build. `explore/symmetry/mod.rs::Rule` has eleven variants, and the witnesses are as follows.

| Rule | Witness |
|---|---|
| `OrderedId`, `IdAgainstLiteral`, `MixedIds`, `OwnerLiteral`, `OwnerChoice`, `UnlinkedCreate` | `explore/symmetry/witnesses.rs::*_has_a_witness`, one unit test each |
| `AbsentOwner` | `explore/symmetry/witnesses.rs::absent_owner_has_a_witness`: a guard on `Place` that reads the new order's key before the step lets orders go only under the shop in slot 0, which a permutation of the shops does not preserve |
| `JointTooLarge` | none needed. `explore/symmetry/witnesses.rs::joint_too_large_is_a_cost_cap` (release jobs) drops it and shows that the quotient is still a bisimulation with the plain run's verdicts |
| `Observed` | 2 of its 6 reasons, `obs` and `input`: `cli/tests/engine_corpus.rs::each_h_reason_a_case_shows_has_a_witness`, in `shadow` builds only. The other 4 have none |
| `Reduced` | none for any of its 7 reasons |
| `PinnedStart` | `explore/symmetry/witnesses.rs::pinned_start_has_a_witness`: with it dropped the quotient stays a bisimulation, but a canonical initial form need not be an initial state, and the lifted counterexample fails the always-on replay (`NotInitial`). So the rule guards the traces, not the verdicts |

So eleven reasons have no witness: the seven of `Reduced` (`explore/symmetry/snapshot.rs::G_T`,
the reasons of `Reduction::fixed_why`) and four of the six of `Observed`
(`explore/symmetry/snapshot.rs::H`, those of `Extended::fixed_why`).
`explore/symmetry/snapshot.rs::KEPT` lists ten of them as kept without a witness of their own,
the snapshot being their witness: six `Reduced` reasons (`S var`, `input`, `named by S`,
`named by an input`, `bit key`, `S action param`) and the four `Observed` reasons
(`named by obs`, `named by an input`, `stub`, `named by T`). `Reduced:S` is left out of `KEPT`
because `S var` implies it: an `S` entity's existence is an `S` variable, and
`reduce/mod.rs` asserts, in every build, that no entity has the reason `S` without `S var`.
The snapshot reports that every scan rule (the nine of `explore/symmetry/snapshot.rs::SCAN`,
`PinnedStart` among them) fires in no cone of the samples and the engine corpus. A missing
witness does not affect soundness, which the subgroup argument gives: the risk is a reason
that is missing, not one without a witness. Whether each rule and reason is needed is open.

**Canonical forms (A21).** `explore/symmetry/canon.rs::Canon::canonical` returns the least layout over
`G_s` while it branches on at most `BRANCH_CAP` (4,096) tied orders, and some member of the class past
that. Theorem A18 needs only "some member": the run reaches every class, and a class stored twice
under two forms only inflates the printed count, which a note under a safety cone's line then marks as an upper bound (the count of a safety cone or a property run up to symmetry reads `about` in any case, and a property's line has no such note). The argument is P-full given A18 for the checks the first group of the next paragraph names:
state rules and `always`, whose value on a state is invariant under `G_s`, `after` assertions,
which read the concrete step, and `NeverRuns`, which reads edge labels. For invariants, `proofs/lean/RdraIsh/Symmetry.lean::quotient_holds_iff`
proves it for any `can(s) = π(s)(s)`, `π(s) ∈ G_s`, from A18's commutation, and
`proofs/lean/RdraIsh/SymActions.lean::a18_holds_iff` from A18's hypotheses. The checks that read
the annotated quotient (deadlocks, liveness) follow a binding or a slot through the stored
permutations. For liveness, Theorem A23 takes (Canon), any member of the orbit as a function of
the state, which `Canon::canonical` still is past the cap: it keeps the first `BRANCH_CAP` branches. So A23
gives liveness past the cap, P-full relative to A23's hypotheses. Deadlocks are entity-cone
findings, which A23 covers only by a sketch, so their soundness past the cap is P-sketch.
R: every call checks, from the state and the group alone, that the permutation it reports
is an element of `G_s`: a permutation of each class's slots that fixes the classes the group
leaves out and every absent row (`explore/symmetry/canon.rs::perm_fault`). The form is `apply` of that
permutation, the last thing the search writes, and a debug or `shadow` build checks that too
(`::member_fault`). So every stored state is a member of its orbit, which is all A18 needs,
on every run and past the cap too. A fault stores the state as itself, which is a member,
and counts it as cut, so a safety cone's note marks the count an upper bound; it prints a warning, and a debug or
`shadow` build panics. Each clause fails on a fault planted in the search
(`explore/symmetry/tests.rs::a_planted_canonical_form_fails_the_membership_clause_it_breaks`).
M: `Twin::Canonical` compares the canonical form with the least layout over every element of
`G_s` when `|G_s| ≤ 6^4 = 1,296`. The other half of (Canon), that the member is a function of
the state though `Canon` keeps its scratch between calls, is read from the code; the
exhaustive tests reuse one `Canon` over every state of their layouts. D: those tests hold each form to
`explore/symmetry/reference.rs::canonical`. U: `explore/symmetry/tests.rs::past_the_branch_cap_a_state_is_cut_and_stays_in_its_orbit`,
`explore/symmetry/witnesses.rs::past_the_branch_cap_the_verdict_stands` (release jobs: `formal-verify`).

**Which checks read a run up to symmetry soundly.** A check whose value on a state is invariant under
`G_s` (every state rule and `always`: they quantify over all bindings), a check of the concrete triple
`(state, params, successor)` before canonicalization (`after`), and a check of which
actions label some edge (`NeverRuns`) is decided on the run up to symmetry exactly as on the plain run,
by Theorem A18. Checks that compare two stored states slot by slot across an edge (deadlocks) or
follow one binding along a path (liveness) read an *annotated* quotient: each edge keeps the
permutation `σ` that took its concrete successor to the stored one, and a binding moves by `σ`
(`explore/orbit/liveness.rs::OrbitRun::decide_liveness`, `explore/orbit/findings.rs`). `stable`,
`unchanged`, `precedes` and `can_reach` are not run up to symmetry:
`explore/properties.rs::TransitionSystem::decide_property` runs `stable`, `unchanged` and `precedes`
on the plain restricted cone, and `verify` calls no orbit reader for them (`decide_always` reads
only `always`). An `always` runs up to symmetry only on a cone the sub-lifecycle reduction
leaves whole (`cli/src/verify/jobs.rs::PropertyJob::symmetric`: `reduction().is_none()` for
`LtlKind::Always`); under `--symmetry always` (the default is `never`), `eventually` and `leads_to` run up to symmetry on any cone whose group moves
some rows, unless an earlier plain run decided the property or its reduced cone is a safety cone's system, which one plain run decides for both (`cli/src/verify/shared.rs::Shared::new`). On a reduced cone only the `Plain` run is read up to symmetry: its `ok` decides the property, and its counterexample sends the property to the plain runs (`cli/src/verify/native.rs::liveness_up_to_symmetry`, through `native_property`), so the `WF_vars(Next)` run of Theorem A15 is never read up to symmetry; if the first of those plain runs says `ok`, the verdict is a tool error. A run up to symmetry gathers no view patterns (`run_orbits` runs without views).

**Theorem A23 (liveness up to symmetry).** An *annotated run* of the quotient is a sequence of
stored states `r_n`, concrete successors `t_n` (a step of `r_n`, or `t_n = r_n`, a stutter) and
permutations `σ_n ∈ G_{t_n}` with `r_{n+1} = σ_n(t_n)`, whose first state is an image `g(c)`,
`g ∈ G_c`, of an initial state `c` (`proofs/lean/RdraIsh/SymmetryLiveness.lean::ARun`). The run
the code stores has `r_0 = can(c)`, `r_{n+1} = can(t_n)` and `σ_n = π(t_n)` (`RunOf`). The binding
moves along it by the `σ_n`, and so does each fair instance; the instance's sequence is its
*thread*. A thread's instance is taken by the step `r_n → t_n` (D20 with τ: `t_n ≠ r_n` and the
step has a label of the instance), so an orbit self-edge (`t_n ≠ r_n`, `σ_n(t_n) = r_n`) is a
move. The run is *thread-fair* when every thread enabled at every `r_n` from some point on is
taken infinitely often (`AFair`). It *stops only where the rule allows* when, from any point
after which `t_n = r_n` forever, the stop rule holds at `r_n` (`AStops`). It *violates* the
property for a binding `b` when the trigger of the moved binding holds at some `r_i` and the goal
of the moved binding fails at every `r_j`, `j ≥ i` (`AViolates`). An *annotated lasso* repeats
`(r_n, t_n, σ_n)` with a period `q > 0` from some `k` on (`ALasso`).

Hypotheses, each named by the Lean structure that states it:

- (Sym) Theorem A18's commutation on a set `W`. Every step from a state of `W` commutes with every
  `g ∈ G_s` and keeps `g ∈ G_t`. Also, `G_{g(s)} = G_s` for `g ∈ G_s`, each `G_s` is closed under
  composition and inverse, the initial states are closed under every `G_s` (G3), and `W` holds
  the initial states and is closed under steps and under every `G_s` (`SymOn`).
  `proofs/lean/RdraIsh/SymActions.lean::symOn` derives it from A18's hypotheses, with `W` the
  states whose absent rows hold base values.
- (SymLive) `g` acts on fair instances and on bindings, with the composition and inverse laws,
  and maps a label of a fair instance to a label of its image (`SymLive`).
- (LiveEqui) For `g ∈ G_s`, with the binding moved by `g`, three parts hold (`LiveEqui`). The
  trigger reads the same on `s` and `g(s)`. The goal reads the same on the states of a set
  `after(b)` that holds wherever the trigger of `b` holds and that every step keeps. The stop
  rule reads the same on `s` and `g(s)`.
- (Canon) `can(s) = π(s)(s)` with `π(s) ∈ G_s`: any member of the orbit, as a function of `s`
  (`SearchSym.lean::Canon`; the theorems of `SymmetryLiveness.lean` take its fields `can`, `π`,
  `hcan`, `hπ` as arguments).
- (Finite) The reachable states lie in a finite list, and every `G_s` is finite
  (`FiniteGroups`).

Then a property holds for every binding under `Fair_P` and the stop rule iff no annotated lasso
of the canonical quotient violates it for any binding while it is thread-fair and stops only
where the rule allows (`SymmetryLiveness.lean::a23_on`; `SymmetryLiveness.lean::a23` with (Sym) on
every state). Without (Finite) the same holds with annotated runs in place of lassos, with (Sym) on every state
(`SymmetryLiveness.lean::a23_iff`; with (Sym) on `W`, through step 1's restriction). The stop rule of `Plain` is `True`, and that of `WfNext`,
`¬Moves`, is one the group preserves (`stop_moves_equi`).

*Proof.* The theorems named are those of `proofs/lean/RdraIsh/SymmetryLiveness.lean` unless
stated otherwise.

1. *Restriction to `W`* (`restrict_reach_iff`, `restrict_behaviour_iff`, `restrict_enabled_iff`,
   `restrict_takes_iff`, `restrict_moves_iff`, `restrict_liveHolds_iff`, `SymOn.toSym`). Let
   `T|W` have `T`'s initial states and `T`'s steps from the states of `W`. `W` holds the initial
   states and is closed under steps, so `T|W` has `T`'s reachable states and behaviours. At a
   state of `W` it has the same enabled instances, taken instances and moves. So each liveness
   verdict of `T` is that of `T|W`, under a stop rule that agrees with `T`'s on `W`. On `T|W` the
   commutation holds at every state, since a step of `T|W` starts in `W`. Steps 2 to 7 take it on
   every state, on `T|W`.
2. *The group preserves fairness* (`takes_act`, `enabled_act`, `moves_act`, `stop_moves_equi`).
   Let `g ∈ G_s`. Then `s → s'` takes `f` iff `g(s) → g(s')` takes `g(f)`. Forward: `s' ≠ s`
   gives `g(s') ≠ g(s)`, since `apply` is injective. A label `l` of `f` with `s →_l s'` gives
   `g(s) →_{g(l)} g(s')` by (Sym), and `g(l)` is a label of `g(f)` by (SymLive). Backward: the
   same for `g⁻¹ ∈ G_{g(s)}`. An instance is enabled where a step takes it, so `f` is enabled at
   `s` iff `g(f)` is enabled at `g(s)`. For the same reason `Moves(s)` iff `Moves(g(s))`, so
   `¬Moves` meets the stop part of (LiveEqui).
3. *Frames* (`Framed`, `orbitSeq_frame`, `Framed.fair_iff`, `Framed.stutter_iff`,
   `Framed.stops_iff`, `Framed.violates_iff`). Call `(Θ_n)` frames of an annotated run `(r, t, σ)`
   over a sequence `c` when `Θ_n ∈ G_{c_n}`, `r_n = Θ_n(c_n)`, `t_n = Θ_n(c_{n+1})` and
   `Θ_{n+1} = σ_n Θ_n`. Then the thread of `Θ_0(f)` is at `Θ_n(f)` at step `n`, and the moved
   binding of `Θ_0(b)` is `Θ_n(b)`. Through step 2 at each `n`, three facts follow:
   - The run is thread-fair iff `c` satisfies `Fair_P`. Each thread is the image under `Θ_0` of
     an instance of `c`, and each instance of `c` has its image, `Θ_0` being a bijection.
   - `t_n = r_n` iff `c_{n+1} = c_n`. So, as the group preserves the stop rule, the run stops
     only where the rule allows iff `c` does.
   - The run violates the property for `Θ_0(b)` iff `c` violates it for `b`. The trigger reads
     the same by (LiveEqui). Every state of `c` at or after one where the trigger holds is in
     `after(b)`, by (LiveEqui) along the steps of `c` (a stutter keeps the state). There the goal
     reads the same.
4. *Lift* (`liftSeq`, `ARun.lift`). An annotated run with `r_0 = Θ_0(c_0)`, `c_0` initial and
   `Θ_0 ∈ G_{c_0}`, has frames over a behaviour: `c_{n+1} = Θ_n⁻¹(t_n)` and
   `Θ_{n+1} = σ_n Θ_n`, as `explore/orbit.rs::lift_path` accumulates its frame. By induction on
   `n`, `Θ_n ∈ G_{c_n}` and `r_n = Θ_n(c_n)`. Then `Θ_n⁻¹ ∈ G_{r_n}`, and (Sym) maps the step or
   stutter `r_n → t_n` by `Θ_n⁻¹` to `c_n → c_{n+1}`. A step keeps `Θ_n` in the group, so
   `Θ_n ∈ G_{c_{n+1}}`, and `σ_n ∈ G_{t_n} = G_{c_{n+1}}`, so `Θ_{n+1} ∈ G_{c_{n+1}}`. Last,
   `r_{n+1} = σ_n(t_n) = Θ_{n+1}(c_{n+1})`.
5. *Projection* (`projFrame`, `project`). A behaviour `c` has frames of a run the code stores:
   `Θ_0 = π(c_0)`, `Θ_{n+1} = π(Θ_n(c_{n+1})) Θ_n`, `r_n = Θ_n(c_n)`, `t_n = Θ_n(c_{n+1})` and
   `σ_n = π(t_n)`. `Θ_n ∈ G_{c_n}` by the induction of step 4, with `π(t_n) ∈ G_{t_n}`. `t_n` is
   a step or a stutter of `r_n` by (Sym). By (Canon), `r_{n+1} = π(t_n)(t_n) = can(t_n)` and
   `r_0 = can(c_0)`.
6. *On runs* (`a23_lift`, `a23_project`, `a23_iff`). Take a thread-fair annotated run that stops
   only where the rule allows and violates the property for `b'`. Step 4 lifts it to a behaviour,
   and step 3 makes that behaviour satisfy `Fair_P`, stop only where the rule allows, and violate
   the property for `Θ_0⁻¹(b')`. Conversely, step 5 projects a behaviour with those properties for
   `b` to a run the code stores, and step 3 gives it those properties for `Θ_0(b)`.
7. *Lassos* (`Behaviour.lean::lasso_of_behaviour`, `SymmetryLiveness.lean::project_lasso`, `a23`, `SymmetryLiveness.lean::a23_on`). Since a
   lasso is a run, one direction is step 6. For the other, fold a behaviour `c` that satisfies
   `Fair_P`, stops only where the rule allows and violates the property at index `i` into a
   lasso with the same three properties. With finitely many reachable states, some segment
   `[n_0, m)` with `n_0 ≥ i` and `c_m = c_{n_0}` holds every state and every step that `c`
   takes after `n_0` (`Behaviour.lean::recurrent_segment`). The lasso runs `c` up to `m` and
   then that segment forever.
   - An instance enabled at every state of the segment is enabled at every state after `n_0`.
     So `Fair_P` makes `c` take it after `n_0`, on a step that the segment holds.
   - If the lasso stutters forever at `q`, the segment holds `q` alone, so `c` stays at `q`
     after `n_0`, and the stop rule holds at `q`.
   - Each state of the lasso after `i` is a state of `c` after `i`, where the goal fails.

   Step 5 projects that lasso to an annotated lasso. Let the lasso repeat with period `q` from
   `k`. The frames `Θ_{k+jq}` lie in the finite `G_{c_k}`, so two of them are equal,
   `Θ_{k+j_1q} = Θ_{k+j_2q}` with `j_1 < j_2` (`repeats_in`). `Θ_{n+1}` is a function of `Θ_n`
   and of `c_{n+1}`, which is periodic. So the frames are periodic, with period `(j_2 − j_1)q`,
   from `k + j_1q` (`periodic_of_recurrence`), and with them `r`, `t` and `σ`. Step 3 carries
   the three properties to it. Step 1 gives `a23_on` from `a23`. ∎

**The lemmas on a quotient cycle.** These lemmas serve the code's lasso lift and its per-cycle
rule, which steps 1 to 7 do not use.

- *The group is constant on a cycle* (`ARun.mem_succ`, `ARun.mem_const`). Along an annotated run,
  `g ∈ G_{r_n}` gives `g ∈ G_{r_{n+1}}`: a step keeps `g`, and `G_{σ_n(t_n)} = G_{t_n}`. So the
  groups only grow. On a lasso from `k` with period `q` they come back after `q` steps, so
  `G_{r_n} = G_{r_k}` for `n ≥ k`, and each `σ_n ∈ G_{r_{n+1}} = G_{r_k}`.
- *Finite order* (`order_exists`). The composite `P = σ_{k+q−1} ⋯ σ_k` lies in the finite
  `G_{r_k}`, so two of its powers are equal, `P^{j_1} = P^{j_2}`. As `apply` is injective,
  `P^d` with `d = j_2 − j_1 > 0` acts as the identity on states, instances and bindings.
- *Lasso closure* (`lasso_closure`). Over `d` copies of the cycle, the lift of step 4 comes back
  to its concrete state. So the lift of an annotated lasso is a concrete lasso of period `dq`.
- *Thread pieces* (`threadFair_iff_pieces`). On an annotated lasso every thread is periodic, with
  one period for all threads. A thread is fair iff, within one period, it takes its instance on
  some edge or meets a stored state where the instance is not enabled.

`can` need only pick a member of the orbit, as a function of the state, so the theorem holds
past `BRANCH_CAP` too (A21). Commutation on reachable states alone is not enough: a stored state
is an image `g(s)` of a reachable `s`, which need not be reachable when `g` was not in the group
of an earlier state on the path to `s` (`SymmetryLivenessExample.lean::reach_only_counterexample`).

*Discharging the hypotheses on the code's runs.* (Sym) is Theorem A18 (`symOn`). (SymLive):
`Group::map_slot` moves a binding slot by slot, the slot of each parameter by its entity's class. A fair instance `(a, κ)` restricts a binding to the
slots of `a`'s non-`New` parameters (`types.rs::Property::fair_instance`), so when a step's
binding `p` extends `κ`, `g(p)` extends `g(κ)`. This is read from the code. (LiveEqui): the
trigger, `present ∧ link`, reads rows that are present. The scan applies (G1) to the predicates
of properties as to guards (`explore/symmetry/breaks.rs::scan`). So step 4 of A18's proof,
applied to the trigger, makes it read the same on `s` and `g(s)`. Take `after(b)` to be the
states at which every row of `b` is present or deleted. The trigger implies it, and a step keeps
it, since a slot never becomes absent again. The trigger of N9's search is D21's
`trig_b ∧ cause_b`. `cause_b` is a predicate of the property too, so the scan applies (G1) to
it, and it is read where the trigger holds, where the rows of `b` are present. On it, the goal reads owners only on rows that
`apply` relabels (G5), so by (G1) it reads the same. (G6) above argues this for every read of a
property. The stop rule of `Plain` is `True`; that of `WfNext` is step 2's `¬Moves`. This
discharge is paper only: the Lean model has no properties, and
`SymActSearch.lean::orbit_verdict` takes (LiveEqui) as a hypothesis. (Canon) has two halves.
That `explore/symmetry/canon.rs::Canon::canonical` returns `apply(π, s)` for a `π ∈ G_s` is
checked on every call for `π` (`perm_fault`, A21), and for the form in a debug or `shadow`
build. That it computes `π` from `s` alone, past `BRANCH_CAP` keeping the first branches, is
read from the code. `Twin::Canonical` checks the least layout when `|G_s| ≤ 1,296`. (Finite): the domains are bounded, and `G_s` is a product
of permutation groups of finitely many slots. The fair instances enabled at a state are
finitely many, since each is an action and a tuple of slots.

*The search.* `explore/orbit/liveness.rs::Product::search` does not enumerate lassos. It searches
pairs `(r, b)` of a stored state and a binding. `proofs/lean/RdraIsh/SearchSym.lean` defines what
the search computes, and names the code that computes each part
([proofs/lean/README.md](../../proofs/lean/README.md#the-liveness-searches)):

- A real edge from `r` to a concrete successor `t ≠ r` takes `(r, b)` to `(can(t), π(t)(b))`
  (`REdge`, `pn`). The goal-free pairs and the real edges between two of them form a graph
  (`PN`, `PEdge`). Its components are the sets of mutually reachable pairs (`SameP`).
- A thread node `(u, x)` is a pair `u` and a fair instance `x`. An edge along `t` inside the
  component takes it to `(pn(t)(u), π(t)(x))` (`TEdge`). A *piece* is a component of that graph
  with the direction of its edges forgotten (`Conn`). A node is *covered* when its instance is
  not enabled at its stored state, or an edge of the component from it takes its instance
  (`Covered`).
- A component is *fair* when it has a cycle (a second pair, or a pair with an edge to itself,
  `Candidate`) and every piece holds a covered node (`FairPComp`). A *stop pair* is goal-free,
  has no fair instance enabled, and meets the stop rule (`PStop`).
- The search *accepts* when a stored pair where the trigger holds and the goal fails reaches, by
  pair edges, a stop pair or a pair of a fair component (`OAccepts`).

**Theorem A23 for the search.** Assume the hypotheses of A23, a finite list of the fair instances
enabled at each state, and a stored graph that is the complete run of the quotient. Then the
search accepts iff some binding has a behaviour of `T` that satisfies `Fair_P`, stops only where
the rule allows, and violates the property (`SearchSym.lean::oAccepts_on_iff`). That holds iff
N9's search on `T` accepts for some binding (`SearchSym.lean::oAccepts_on_iff_accepts`). So the
property holds for every binding iff the search does not accept
(`SearchSym.lean::liveHolds_iff_not_oAccepts_on`), iff no annotated lasso as in A23 violates it
(`SearchSym.lean::not_oAccepts_on_iff_lassos`). With A18 from (G1)–(G6), this is
`SymActSearch.lean::orbit_verdict` (and `SymActSearch.lean::orbit_verdict_wfNext` under
`WF_vars(Next)`).

*Proof.* The theorems named are those of `proofs/lean/RdraIsh/SearchSym.lean` unless stated
otherwise.

1. *Restriction* (`quotient_restrict_W`, `restrict_rEdge_iff`, `restrict_lists`). The search runs
   on `T|W`. Its stored states lie in `W`, since each is an image of a reachable state and `W` is
   closed under every `G_s`. From a state of `W`, `T|W` has `T`'s real edges and `T`'s enabled and
   taken instances (A23, step 1). The lists of reachable states and enabled instances given for
   `T` serve `T|W`. Steps 2 to 5 take the commutation on every state, on `T|W`.
2. *A thread edge can be walked back* (`TEdge.reverse`, `Conn.star`). Let a thread edge go from
   `a` to `b` inside a component. The pairs of `a` and `b` lie in that component, so a path of
   pair edges leads back from the pair of `b` to the pair of `a`. The edge and that path close a
   walk at the pair of `a`. As on a quotient cycle, the composite permutation `P` of the walk lies
   in the group of the stored state of `a`, and some `P^d`, `d > 0`, acts as the identity on
   instances. So `d` rounds of the walk, followed from `b`, bring the thread back to `a`. A piece
   is therefore strongly connected: from each node of a piece a path of thread edges reaches every
   other node.
3. *(⇐) An accepted pair gives a fair violating behaviour* (`Candidate.cycle`,
   `FairPComp.cover_one`, `FairPComp.cover`, `run_of_parts`, `behaviour_of_oAccepts`). Let a
   stored pair `s`, where the trigger holds and the goal fails, reach an end `e` by pair edges.
   - If `e` is a stop pair: take the stored path to the state of `s`, the pair path to `e`, and
     a stutter at `e` forever. The run violates the property, since the binding the trigger holds
     for moves along goal-free pairs. It is thread-fair, since from some point it stays at `e`,
     where no fair instance is enabled. It stops only at `e`, where the rule holds.
   - If `e` lies in a fair component: for a pair `u` of the component and an instance `y`, the
     piece of `(u, y)` holds a covered node. By step 2 a path of thread edges reaches that node.
     A walk inside the component follows the path, then the covering edge or a closed walk (the
     component has a cycle), then returns to `e` (`FairPComp.cover_one`). Take the finite list of
     the instances enabled at the stored state of `e`. One such walk per instance on the list,
     each starting where the previous walks left that instance's thread, is a closed walk at `e`
     with at least one edge. On it the thread of every instance enabled at `e` is covered
     (`FairPComp.cover`). This is the one use of the list of enabled instances. The run repeats
     that loop forever. At the start of each round every thread is at `e`, with some instance. If
     that instance is not enabled there, the thread is covered at once; if it is enabled, the
     thread is covered within the round. So a thread enabled forever is taken infinitely often,
     and the run is thread-fair. It never stutters forever, and it stays in goal-free pairs.
   - The parts form an annotated run (`run_of_parts`). Step 6 of A23 lifts it to a fair violating
     behaviour of `T` (`SymmetryLiveness.lean::a23_lift`).
4. *(⇒) A fair violating behaviour makes the search accept* (`SearchSym.lean::skipFrame`, `skipFrame_mem`,
   `SearchSym.lean::oAccepts_of_lasso`, `SearchSym.lean::oAccepts_of_behaviour`). Fold the behaviour into a lasso `c` (A23,
   step 7), violating for `b_0`. Take frames that stay put on a stutter: `Θ_0 = π(c_0)`;
   `Θ_{n+1} = Θ_n` when `c_{n+1} = c_n`, else `π(Θ_n(c_{n+1})) Θ_n`. Then `Θ_n ∈ G_{c_n}`, as
   in A23's step 5. The pairs `P_n = (Θ_n(c_n), Θ_n(b_0))` are stored pairs. They are equal
   across a stutter, and joined by a pair edge across a move: the edge is real, by the
   injectivity of `apply`. From the violation on they are goal-free, by (LiveEqui) on
   `after(b_0)`. They repeat, since the frames at the base state of the lasso lie in one finite
   group, as in A23's step 7. Two cases remain:
   - If the lasso settles at `c_A`, then `P_A` is a stop pair. An instance enabled at `c_A` would
     be enabled forever and never taken, since a stutter takes nothing, against `Fair_P`. The
     stop rule holds at `c_A`, and so at its image.
   - Otherwise the repeated pairs lie in one component, which has a cycle. Take a node `a_0` of a
     piece. Its pair lies in the component, so a path of pair edges leads from it to `P_A`. That
     path carries `a_0` by thread edges to a node `(P_A, Θ_A(f))` of the same piece. Along the
     lasso from `A`, the thread of `f` moves by thread edges inside the component, so it stays in
     the piece. If no node of the piece were covered, then by step 2 of A23 at each frame, `f`
     would be enabled at every `c_m`, `m ≥ A`, and never taken, against `Fair_P`. So the
     component is fair.

   The pair at the violation reaches `P_A` by pair edges along the lasso.
5. *Verdicts* (`oAccepts_iff`, `oAccepts_iff_accepts`, `not_oAccepts_iff_lassos`, and their `_on`
   forms). Steps 3 and 4 give the first equivalence. `Search.lean::accepts_iff` (N9) gives the
   second. Theorem A23 gives the last. ∎

*The code's pieces* (`threadsCovered_iff`, `fairPComp_iff_code`).
`explore/orbit/liveness.rs::Product::threads_covered` builds the pieces with union-find over the
nodes of enabled instances only. It marks a node in three cases: an edge of the component takes
its instance; an edge goes from it to a node whose instance is not enabled; or an edge comes into
its pair from a pair where no enabled instance moves to its instance. This is the criterion of
the search. Take an enabled node of a piece that holds a covered node. Either the path to that
node stays among enabled nodes and ends at an edge that takes its instance, or the path leaves
the enabled nodes at an edge whose enabled end the code marks in its second or third case.
Conversely, each mark of the code is a covered node of the full thread graph, or one edge away
from one.

*Certificate.* Every build holds the search's witness of no counterexample to the criterion
above on the recorded pairs before an `ok` or a `not decided` prints
(`explore/orbit/liveness/certify.rs::Product::search_faults`). The witness is what
`Product::search` leaves: the component of each pair, the fair flag per component, the stop
pairs and the backward walk `toward`. The checker re-derives `PN` from the goal on each pair,
reads each pair edge through the edge's permutation, and builds no adjacency over all pairs,
only the inner edges of one component at a time. It checks
eight clauses:

1. `Moved`: per permutation of the run, the tables `Product::new` built say what the
   permutation does to each binding and each fair instance (`Group::map_slot` on the binders
   and on the instance's keying slots; on a reduced cone an instance of an action the reduction
   skips maps to itself), and no two instances go to one.
2. `Order`: every pair edge of `PN` goes from a component to one numbered no higher.
3. `Strong`: every component of more than one pair whose fair flag is off is strongly
   connected: its first pair reaches every pair of it, and every pair of it reaches the first,
   by pair edges inside it.
4. `FairComponent`: each component's fair flag is the one recomputed from its pairs: a cycle
   (`Candidate`), no pair at or past `expanded`, and every piece covered, with the three
   marks of `threads_covered` and union-find over the threads of the component at once. The
   third mark reads the instance an enabled one comes from by the inverse of the instance
   table.
5. `Stop`: each pair's stop flag is `PStop` under the stop rule, with the cut at `expanded`.
6. `End`: every stop pair and every pair of a fair component has `toward ≠ NONE`.
7. `Closure`: for every pair edge `u → v` of `PN`, `toward(v) ≠ NONE` gives `toward(u) ≠ NONE`.
8. `Start`: no pair with `toward ≠ NONE` has the trigger and the cause.

If every clause holds, the search does not accept (`OAccepts`) on the recorded pairs. Let a
pair with the trigger and the cause reach an end `e` by pair edges. If `e` is a stop pair,
clauses 5 and 6 set `toward` at `e`. Otherwise `e` lies in a fair component `S` in the sense of
`FairPComp`, a set of mutually reachable pairs. The numbers of the computed components never
rise along a cycle (clause 2) and come back, so `S` lies in one computed component `D`. If
`D`'s flag were off, `D` would hold one pair (and then `D = S`) or be strongly connected
(clause 3), and so equal `S`, which is a maximal set of mutually reachable pairs. Its
recomputed flag is then `S`'s, which is set, against clause 4. So `D`'s flag is on and clause 6
sets `toward` at `e`. Clause 7 carries it back along the path, and clause 8 leaves no start.
Clause 3 is needed because, unlike N9's flag, the criterion of the pieces is not monotone in
the component: a set that also holds pairs of another component can hold a piece no edge
covers, and so lose a flag its strongly connected part has.

The checker shares with the search the stored states and edges, `is_real`, the permutations,
the property's bindings, the fair instances of the run's bindings, the sorted list of enabled
instances and `moves_on` per stored state (`Product::new`), `holds_bound`, `triggers` and
`expanded`. That each edge's permutation takes the edge's concrete successor to its target is
not checked here: it needs the successor, so a second expansion of every stored state. The run
checks at canonicalization that the permutation lies in `G_t` (A21), the lasso lift checks
each edge of a counterexample, and `Twin::OrbitLiveness` checks every edge in a `shadow`
build when the plain run completes within 200,000 states. A fault is `LassoFault::Search`: the CLI reports a tool error for the property, prints
no verdict, and a debug or `shadow` build panics with a message that starts `shadow:`.

*(LiveEqui) on the run.* `OrbitRun::decide_liveness` also checks part of (LiveEqui), in every
build (`Product::initial_faults`, `Product::lasso_faults`). On every initial state `c`, with
`π = π(c)` from `Canon::canonical`, the trigger reads the same on `(c, b)` and `(π(c), π(b))`
for every binding `b`, and so do the cause and the goal where the trigger holds, which lies
in `after(b)`. On a counterexample, every state of the lifted lasso from its start on is
`τ_j(r_j)` for the stored state `r_j` of its pair and the permutation `τ_j` the lift carries.
The trigger and the goal read the same on `(r_j, b_j)` and `(τ_j(r_j), τ_j(b_j))`, the cause
where the trigger holds, and `τ_j(b_j)` is one binding for every `j`, as step 3 of Theorem A23's proof has it. The goal is compared at every such state, since each lies in `after(b)` once the
trigger held at the start. A fault is `LassoFault::Equivariance`: a tool error, no verdict,
and a panic in a debug or `shadow` build. This is (LiveEqui) on those states only. On the
other stored states, and for the other elements of `G_s`, it rests on the discharge above.

*Read from the code, not derived.* The theorem states the search's acceptance criterion on a
complete graph. These steps from it to the code are read from the code:

- The graph is complete. N10's cut at `expanded` on a capped graph is not modelled; the
  certificate recomputes it from the value of `expanded`, which is read from the code.
- `OrbitRun::is_real` is `REdge`'s `t ≠ r`. `explore/probe.rs::Probe` classifies a move as a
  stutter (`Loop`) exactly when its successor is its source, and as an orbit self-edge
  (`OrbitSelf`) when its canonical form is the source.
- The permutation the run stores for an edge is `π(t)` of the edge's concrete successor
  (`RunOf`), and `Canon::canonical` is a function of the state.
- The lists of the fair instances enabled at each stored state, which the certificate shares,
  and the choice of binding and start of a counterexample, are not modelled.
- The counterexample the code builds (the walk, the fair loop, the lasso lift and its
  `MOST_COPIES`) is not modelled. It certifies itself at run time (N11, N16).

The orbit search on a reduced cone, and the run of `S` up to `H` (A22), are not modelled.

**The entity-cone findings up to symmetry (P-sketch).**
`explore/orbit/findings.rs::OrbitRun::state_model_findings` reads the witnesses, the runs and
the never-runs off stored states and action labels, as a plain run does. A18 makes those the
same on every member of an orbit. A `.when` arm compares a slot across an edge, so it reads the
edge's concrete successor: the stored target taken back through the edge's permutation. The
deadlock pass follows one slot along paths, so it runs on (stored state, slot) pairs, with the
edge's permutation `σ` taking slot `j` of the concrete successor to slot `σ(j)` of the stored
target. A slot is a binding of one row. Steps 3 to 5 of A23, with a slot in place of a binding,
carry each pair of the plain pass to a pair of the stored graph through the frames, and back. One
step is not derived: that the deadlock criterion of the pass (an instance stuck at a value, its
exits and what blocks each) reads the same on `(s, j)` and `(g(s), g(j))`, as (LiveEqui) asks of a
trigger and a goal, so that the pairs pass finds a deadlock exactly at the images of the plain
pass's. No theorem states it, and the Lean model has no deadlock pass.

*Evidence for A23.* For liveness, P-full relative to (Sym), (SymLive), (LiveEqui), (Canon),
(Finite), the list of enabled instances and the complete graph, by the two proofs above. For the
entity-cone findings, P-sketch. M:
- The Lean proofs named in each step. `SymmetryLiveness.lean::a23_on` and
  `SearchSym.lean::liveHolds_iff_not_oAccepts_on` take the commutation on `W` only, and
  `SymActSearch.lean::orbit_verdict` applies the second to A18 from (G1)–(G6) (`symOn`), so no commutation
  outside `W` is assumed.
  - `ExampleSymLive` (`SymmetryLivenessExample.lean`) discharges every hypothesis on two
    interchangeable instances. Its quotient cycle has the swap as its composite and closes after
    two copies. `SearchExample.lean` runs the search on it.
  - `ExampleReachOnly` is a system with commutation on its reachable states whose canonical
    quotient reaches a state its plain run does not.
  - The proofs cover liveness, not the entity-cone findings, and do not read the code.
- The twins `Twin::OrbitLiveness` and `Twin::OrbitStateModels`. `Twin::OrbitLiveness` compares
  with the plain run's `avoid` (`ComponentRun::liveness_reference`), so it tests the quotient
  against N9's implementation, not N9 itself.

D: corpus rule 8,
`core/tests/reduce.rs::an_entity_cone_up_to_symmetry_decides_what_its_plain_run_left_open`
(main only).

**A deleted row keeps its owners (A19).** `Earlier` binds a row by its run mark whatever its existence, so a later step
of a split use case reads the key of a row an earlier step deleted. If a delete reset the key to its
base value (slot 0), that value would not move with `g` while the parent it named did, and the step of
Theorem A18 would fail for every `g` moving slot 0. (G5) removes the case. D: corpus
`sym_deleted_row_owner`.

**Counterexamples.** The stored path `r₀ → … → r_k` lifts forward: `c₀ = r₀`, `θ₀ = id`; for each stored
edge recompute the moves from `r_i`, take the first successor `t` of the edge's action and binding that canonicalizes to `r_{i+1}` with
`σ_i(t) = r_{i+1}`, and set `c_{i+1} = θ_i(t)`, `θ_{i+1} = θ_i ∘ σ_i⁻¹`. By Theorem A18 each concrete step
is a step of the system, and each `θ_i` fixes the absent slots of `r_i`, so creations replay under the
lowest-absent-slot rule. `explore/orbit.rs::replays` replays the lifted trace from an initial state
and returns the `ReplayError` if it does not replay, which the run reports as a tool error
([native.md, N16](./native.md#counterexamples-what-is-checked-before-printing)).
`explore/orbit.rs::lift_path`, which the safety, `always` and deadlock lifts share, returns
`ReplayError::NoMove` when a stored edge has no move of its source, with the edge's action and
binding, whose successor canonicalizes to the stored target. The lasso lift of `explore/orbit/liveness.rs`
(`Product::lift`) returns `ReplayError::NoMove` when an edge is not the move at its place or its
permutation does not take that move to the stored target, which `lasso` reports as
`LassoFault::Replay` (test
`explore/orbit/liveness.rs::tests::an_edge_its_permutation_does_not_explain_is_a_replay_error`).

**Composition with the reduction (A22).** On a reduced cone, `R` runs up to `G_T`, which leaves out every
entity `Reduction::fixed_why` names (each `S` entity, each entity holding an `S` variable or an input and each parent such a
variable names as a key, each entity a bit is kept per row of, and each entity an `S` action binds). Every `g` then fixes the
representative and the class tables' keys, so Theorem A18 applies to `R` as a system. The run of `S` up to
`H` leaves out the entities `Extended::fixed_why` names, so every `h ∈ H` fixes `obs` and the inputs; the
`≈_H`-classes are then a label-preserving bisimulation of `X`, finer than (B1)–(B3)'s coarsest partition,
so `quotient_blocks` on the orbit graph yields unions of orbits with the same blocks. A silent orbit
self-edge stands for a concrete cycle inside its class and marks it (Definition 5, case 3). P-sketch; R:
`assert!` that `H` moves no read variable; M: `Twin::SUpToH`, `Twin::ReducedOrbitRun`; D:
`core/tests/reduce.rs::reduced_cones_up_to_h_decide_what_the_cones_decide`; U:
`cli/tests/engine_corpus.rs::each_h_reason_a_case_shows_has_a_witness` (shadow builds only).

*Evidence for A18.* P-full given (G1)–(G6) in the form `explore/symmetry/breaks.rs::scan` states them, `WF`,
and the two facts of the builder (`Built`), by the proof above. One of its parts is paper
only: a guard's read of a `New` row's owner whose parent's class does not move. (G6) outside
guards rests on the evaluators' presence gates, read from the code, and the least depth on
the search storing the quotient by depth, read from `explore/bfs.rs`. R: every group is held once,
in every build, to (G1)–(G4) and (G6) as stated above (`explore/symmetry/spec.rs::faults`).
M: the Lean proof
`proofs/lean/RdraIsh/SymActions.lean::step_comm` derives the commutation on `W` over a slot-level
model of the cone system. In that model (G1)–(G4) and (G6) are conditions on the syntax of guards
and effects, as `explore/symmetry/breaks.rs::scan` states them, (G5) is the semantics of a delete, and `WF` and
the two facts of the builder are hypotheses. `symOn` gives the `SymOn` that A23 assumes, and
`a18_holds_iff` the verdict of an invariant `G_s` preserves on the canonical quotient. The same
model, read as an action model (`proofs/lean/RdraIsh/SymActModel.lean::model`), meets the
locality `Local` that Lemmas 5 and 6 assume (`local_`). The model
reads an action's effects in list order, where `each_successor` applies the deletes and then the
choices last. It does not model owner `Transition`s, which the scan leaves out with `OwnerChoice`.
It covers neither the reduced cone nor the extended sub-lifecycle (A22). The certificate
check of `scripts/check-lean-syntax.sh` decides `WF`, `Built` and `Hyp` on the systems of the
samples and the corpus and on their cones, each with its own group, `WF` and (G1) of their
predicates outside guards that the syntax has a form for (`SymCheck.lean::SymAct.Fits.check_inv`), and `Group::apply` on
sampled states against the model's `act` (`SymCheck.lean::SymAct.act_tie`);
`SymDepth.lean::SymAct.Sys.a18_depth` is the least depth. Kani: the harness
`explore/symmetry/mod.rs::apply_of_a_composition_is_the_composition_of_applies` proves that `apply` respects
composition (`apply(g∘h) = apply(g)∘apply(h)`) on a 2-slot parent and a 2-slot child; it does not call `canonical`, and no Kani harness
covers the canonical form: one over a single call on a 2-slot parent and a 1-slot child does
not finish in minutes. `Twin::Canonical` (when `|G_s| ≤ 1,296`),
`Twin::OrbitRun`, `Twin::ReducedOrbitRun` (up to 200,000 states). D: corpus `sym_*` cases, rule 8;
for (G6) outside guards, `explore/symmetry/g6.rs::reads_outside_guards_meet_no_absent_owner`.

---

## The havoc split

<!-- derived-from ../cli-reference.md#verify -->

`verify --havoc-split` decides a safety cone first on smaller systems that keep whole a side
grown from one party's entities, or from one variable a check reads, by every action that writes
it, and reduce the rest of the cone to its writes of what that side and the check read. Two
sides that read each other's state that is not monotone fail Lemma 5, so the reduction leaves
such a cone whole; the havoc split needs nothing of the dropped side but (H4) and (H5) below.

**Definition 7 (havoc split).** Let `C` be a cone system with variables `V_C` and actions `A_C`,
and `ρ` one of its invariants or after-assertions, with seed `σ_ρ` and kept set `K_ρ`
(`target_seed`). For an anchor `X ⊆ V_C`:

- `K` is the least set that holds `X` and the writes of every action that is in `K_ρ` or writes
  `K`; those actions are the *kept side* `A_K` (`havoc.rs::kept_side`);
- the *interface* is `I = (σ_ρ ∪ ⋃_{a ∈ A_K} (Rd(a) ∪ Cp(a) ∪ ⋃_{(μ, R_μ) ∈ Mk(a)} ({μ} ∪ R_μ))) \ K`,
  every variable an action of `A_K` reads, its marks included (`havoc.rs::havoc_reads`), and `W` is `K ∪ I` closed under
  `ex` (`TransitionSystem::interface_closure`);
- the *havoc system* is `H = restrict_to_mapped(W, K_ρ, false)` of `C`: an action of `A_K` keeps
  every guard, parameter and effect (its reads are in `W`), an action outside `A_K` that writes
  `W` keeps its effects on `W` and the guards whose reads lie in `W`, and loses its other guards
  and the parameters on entities outside `W` with the guards that name them; every other action
  goes.

The anchors are the variables of each party's entities in `C` and each single variable
of `σ_ρ`, as `mutual_split`'s `T` grows from one; `ρ` takes the anchor with the smallest `W`, a
party's on a tie. A cone is split only when every check's `W` misses some variable of `C`. Checks
with the same `K` and `W` share one `H` (`HavocGroup`).

**Theorem A29 (havoc projection).** Let `H` be a havoc system of `C` for `ρ`. Then `π_W(Reach(C))
⊆ Reach(H)`, and every step `s →_{a,p} s'` of `C` with `s` reachable projects to a step
`π_W(s) →_{a|W, p|W} π_W(s')` of `H` (a stutter when `a` writes nothing in `W`). Hence `H ⊨ ρ ⇒
C ⊨ ρ`, and by Theorem A2 `T ⊨ ρ`.

*Hypotheses and code.*

- (H1) `σ_ρ ⊆ W`, and `H` holds `ρ`: `havoc_faults`, clause `checks`.
- (H2) `W` is closed under `ex` and `H` has no other variable: clauses `existences`, `vars`.
- (H3) Every `a ∈ A_K` reads only `W` (`Rd(a)`, `Cp(a)`, and each mark of `Mk(a)` with what it brings: `havoc_reads`) and has `Wr(a) ⊆ K`, and `H` keeps it whole: clause
  `kept side`, which compares the counts of guards, parameters and effects.
- (H4) Every other action that writes `W` is in `H` with each of its effects on `W` and no more
  guards than it has: clause `interface`.
- (H5) An effect's value on a variable of `W` reads at most that variable, the binding and
  `now`: a literal, a slot, a transition arm of the variable, a choice, a delete's base, a tick.
  This is a reading of `Effect`, the same fact step (3) of Lemma 2 uses.

*Proof.* `I_H = π_W(I_C)` as in Lemma 2. Let `s →_{a,p} s'` be a step of `C`. If `a` writes
nothing in `W`, `π_W(s') = π_W(s)`. If `a ∈ A_K`, then by (H3) its guards, parameters and effects
are those of `a|W`, and they read only `W` (Lemma 2, (1)–(3), with (C1) and (C2) replaced by
(H3)), so `π_W(s) →_{a|W, p|W} π_W(s')`. Otherwise, by Definition 7 `a|W` holds a subset of `a`'s guards,
each reading `W` (`restrict.rs::TransitionSystem::restrict_to_mapped` keeps a guard only when its reads lie in `W`;
clause `interface` checks only that none is added), so each holds on `π_W(s)` and `π_W(s')` as on `s` and `s'`; its parameters are
a subset of `a`'s, each admitted by the same rule on an existence in `W`; and its effects on `W`
are `a`'s, whose values on `W` read only `W` by (H5). So `π_W(s')` is a successor of `π_W(s)`
under `a|W` and `p|W`. Induction on traces gives the inclusion. A state rule reads `σ_ρ ⊆ W`, so a
violating state of `C` projects to a violating state of `H`. For an `after` assertion the checked
step is in `K_ρ ⊆ A_K` and writes `Wr(a) ⊆ σ_ρ ⊆ W`, so it changes `π_W` iff it changes the state,
and its projection violates the post-condition in `H`, as in Theorem A2. ∎

The theorem needs nothing of the dropped side but (H4) and (H5). `K` closed under writers is
what makes (H3) hold for the actions that write `K`, so that the variables of `K` move only by
exact steps (a variable of `σ_ρ` outside `K` is part of the interface, and the dropped side may
move it by a step whose guards outside `W` `H` drops); any larger `W` with the same `K` meets (H1)–(H4) too, which the refinement below
uses. Theorem A29 is a restricted form of the free havoc (`Havoc.lean::free`), which keeps
`K`'s actions whole and sets the interface to any values in one step: `H` lies between `C` and
the free havoc (`Havoc.lean::havoc_le_free`, when no dropped action writes `K`).

**What `verify` does with it.** `cli/src/verify/bfs.rs::havoc_first` runs each `H` of a cone,
reduced by Lemma 5 for its group's checks, before the cone's own explicit run (`bfs_cones`, its `explicit` path: not on a cone that a complete explicit run the entity pass or a property shares already decided; a cone with a havoc split is never decided from its symbolic set). The run evaluates every check `H`
holds and reads only the group's: another may read a step of the dropped side, which `H` does
not keep whole. Every `H` passes its checks to the end: the cone is `ok`, by Theorem A29, and
its line says `decided on its havoc split`. A candidate counterexample of `H` refines it: `W` grows by the reads of every action
outside `A_K` whose name the trace runs (`HavocSplit::refine`, the variables the trace touched),
up to `HAVOC_REFINEMENTS` (4) per cone; a trace that leaves `W` as it is, or a `W` that would be
all of `C`, ends the split, and the cone's own run decides every check, with the note `the havoc
split did not decide it`. A counterexample of `H` is never printed: it is not replayed on `C`.
`H` that stops at a cap or the memory limit, or whose trace does not lift (a tool bug), also
leaves the cone to its own run. The vacuity of a check
(`VacuousRule`) is read off its `H`: a premise no state of `H` meets is met by no state of `C`,
so every warning printed is one the cone's run would print, but a premise met only in `H` hides
one. Temporal properties, `can_reach`, and the entity cones never use the split.

*Evidence.* P-full (this section, given (H5)). M: `proofs/lean/RdraIsh/Havoc.lean`
(`Act.havoc_reach`, `Act.havoc_step`, `Act.havoc_holds`, `Act.havoc_after`, over the action model
of `Actions.lean`, with (H5) as the hypothesis `HavocHyp.d_eff`), and `HavocExample.lean`, a cone
with a dropped variable where the hypotheses are discharged. R: `havoc.rs::havoc_faults` on every
`H` a run builds, refined ones included: a fault is a warning and the cone is decided without the
split, and a debug or `shadow` build panics with `shadow: havoc_split:`. D:
`core/tests/havoc.rs::the_havoc_split_keeps_every_verdict_of_the_samples` holds the verdict on
every split safety cone of at most 30,000 states of the cone test's samples to the cone's,
`::the_havoc_split_keeps_every_verdict_of_microblog_oidc` (main only) does so on microblog-oidc, and
`::a_havoc_without_the_dropped_sides_writes_fails_its_certificate_and_its_verdict` plants the
fault (H4) rules out (`dropped("havoc_writers")`) and shows both the certificate and the
comparison catch it; `cli/tests/verify_havoc.rs` runs `verify` with and without the flag on
small models, and (main only) on microblog-oidc, clinic-ops, patent-ops and the engine corpus, and
compares every verdict.

---

## Bound escalation

<!-- derived-from ../formal-verification.md#proofs-for-any-number-of-rows -->

**What the code does (A25).** `cli/src/verify/escalate.rs::escalate` takes each state rule `i` that the prover
left unproved and that BFS passed at `β` (`passed_at`: a complete run of its cone with no violation of
it other than ones its recheck found to hold, or a cone covered by one that passed, and not a run up to
symmetry, nor a cone its havoc systems or its value classes decided, nor one its symbolic set decided where explicit BFS could not finish it, whose run gives no store to grow from). For `k = 1, 2` it builds `T_{β+k}(M)` with `grown` (every count plus `k`, `None` past 255) and
keeps it only when `same_system` holds (no build error, the same entities, variable count, and rules by
name and site), and explores the rule's cone reduced (`explore_targets_reduced`), unless an earlier rule's run at that
bound planned the same system in the same room, without a deadline, and found no violation of any
check: the rule then takes that run's end (`Clean::taken`), which prints what its own run would. A counterexample its
cone cannot vouch for with `slots` (a free trigger, or more rows of an entity than the cone counts) is
decided again by `recheck_on(…, true, …)`, the refinement loop of [Safety cones](#safety-cones). It
prints `ok at n instances`, `counterexample at n instances`, `not decided at n instances`, or,
when the exact cone's counterexample is not one it vouches for (A2), `tool error at n instances`
with `error[TraceFault]` on
stderr (`cli/src/verify/escalate.rs`, `Recheck::Fault`), where `n = cone_instances` is
`cli/src/state_findings.rs::Instances::of(restrict_to(cone))`, the slot count of each entity of the cone that
decided (the rule's cone, or the last cone of the recheck), printed as one number when every entity
has it and else per entity, as `Loan=4 Member=3`.

**Proposition A25.** A `counterexample at n instances` is a reachable violation of `T_{β+k}(M)`.

*Proof.* The printed counterexample is one the cone that found it vouches for with `slots`: its trace
runs no use case without its event and creates no more rows of an uncounted entity than `β + k`
allows (`Trace::vouched(true)`), so it lifts to `T_{β+k}(M)` itself by Corollary A28′. The run reads
the reduced cone, and point 1 of Theorem A8 says that a valuation of `T_v ∪ obs` breaking the rule is reachable
in `R` iff it is reachable in `C`, so a violation found on `R` is one of `C`. The printed trace is the
lift of A16, checked step by step against `C` in every build. ∎

Under `--instances E=k`, `n` gives each entity's own count, not a maximum over the cone's
entities
(`cli/tests/prove_cli.rs::escalation_names_each_entitys_instances_under_per_entity_bounds`).

**Memory.** Each escalated run is charged to `pool.with_room(min(pool.left(), max(GROWTH × peak, FLOOR)))`
(`core-root/memory.rs::MemoryPool::with_room`), with `GROWTH = 20`, `FLOOR` 16 MiB, and `peak` the store the rule's cone, or the cone that covers it, held at `β`, or, when its symbolic set decided it, the store explicit BFS would hold there as `symbolic/fit.rs::Room::explicit_store` models it;
`verify` always gives BFS a pool (`cli/src/verify/mod.rs` charges its caps to `MemoryPool::share_of`), so the
arm without a pool (`_ => caps`) does not occur under `verify`. The bound is on the run's BFS state stores, a child pool of
BFS's share: the reduction's run of `S` draws on the same child pool
(`reduce/partition.rs` runs it under the caps it is given, with `without_views`, and checks it
for `MemoryCapReached`); the explicit route's partition and the lift are outside it, and on the
symbolic route of A30 the engine's set and the refinement that give the partition are charged to
it too.
The runs go one at a time after every other BFS run and the TLC cone runs, and before TLC's whole-model and state-model runs start, so their stops do not depend on the
schedule. Evidence: P-full for Proposition A25 (above); what the code does and the memory charge
are readings of the code (none written); U: one unit test of `grown`,
`cli/src/verify/escalate.rs::tests::a_rule_takes_the_clean_run_of_an_earlier_rule_on_its_cone` and
`::a_run_that_found_a_violation_is_not_taken`, and `cli/tests/prove_cli.rs::escalation_reports_no_counterexample_past_the_bound_it_prints` and
`::escalation_names_each_entitys_instances_under_per_entity_bounds` (both with z3).

---

## Caps, the memory limit, and `not decided`

<!-- derived-from ../formal-verification.md#memory-state-caps-and-threads -->

**Proposition A24.** Let a run of system `U` (a cone, reduced or not, or `T`) stop at a state cap, the
memory limit, or a time budget.

1. A state BFS admitted is a reachable state of `U`: BFS admits only initial states and successors of
   admitted states. So a safety violation found before the stop is a counterexample of `U`, with the
   same meaning (Theorems A1, A2, A28) as on a complete run.
2. The stopped run yields no `ok` (a proof, B16, at the memory limit or at the caps of `targets.rs::TransitionSystem::run_after_engine`, the run up to symmetry under `--symmetry always`, A18, or the value classes, A31, may still decide the
cone, and its line then says which; a cone whose explicit run the caps of `targets.rs::guard_capped` stopped, after the symbolic engine's cost guard, is decided from the engine's set without the guard, N22, and its line reads as a complete run's): `cli/src/verify/bfs.rs::BfsCone::verdict` maps a `Capped` run with no violation of
   the whole system (`BfsCone::violations`) to `None` (`not decided`), and `decide_liveness` and `decide_liveness_reduced` return `Undecided` when the
   graph is incomplete and no counterexample was found.
3. A liveness lasso on an incomplete graph takes only recorded edges and ends in expanded
   states (`ComponentRun::expanded`: on an incomplete run, the states before the source of the
   last edge), whose successor sets are complete: its loop, or the state where it stops; its
   stem may pass the source of the last edge. It is replayed before it prints.

*Proof sketch.* (1) and (2) are the code paths named. (3) needs that every state with index below the last
edge's source was fully expanded, which holds for the one-thread BFS order; for the parallel BFS it is
theme (c)'s claim that the run computes the one-thread result. ∎

`not decided` means: the run made no claim either way. `BfsCone::verdict` reports a
counterexample found before the stop, and only the cone's other checks stay `not decided`, as
formal-verification.md says. That a stopped native run is not recorded as `ok` for the per-run
comparison with TLC is theme (d)'s (claim T2). D: `cli/tests/engine_corpus.rs::a_capped_graph_decides_nothing_the_full_graph_contradicts` (release jobs)
runs the whole model of every corpus case under every cap below 64 and at each twelfth of its
size, and decides each
`always`, `eventually` and `leads_to` there, never a state rule or `after` assertion, so
it tests the claim for properties only. U, for safety cones:
`cli/tests/prove_cli.rs::a_proof_leaves_an_after_assert_and_a_state_cap_undecided` (with z3)
shows (2): a cone stopped by the memory limit and one stopped by a state cap print
`not decided`, though z3 proves their rules. (1) for a safety cone stopped at a cap rests on
the code path alone; D: `cli/tests/verify_cli.rs::a_safety_cone_stops_once_every_check_on_it_has_failed` (with TLC)
(main only) checks a counterexample from a run that stopped early, once every check on it
failed, against TLC's whole run, which is a stop of another kind.

**A26 (what the memory limit bounds).** The limit is charged by the BFS state stores, the
symbolic engine's structures ([native.md](./native.md#cones-decided-from-a-symbolic-set), N23),
the quotient cache's entries and held runs of `S` (`reduce/cache.rs`),
the predecessor lists of a plain run's deadlock check with the columns and marks it holds
beside them, and, under `--with-tlc`, the TLC heaps. That deadlock check takes its share only when the run's pool
has that much left (`findings.rs::TransitionSystem::backward_bytes`,
`explore/graph.rs::Graph::hold`): with less left it sweeps the run's own moves from the last
state to the first until a sweep marks no state (`findings.rs::leave_sweeping`), builds no
list, and holds its bytes per state outside the pool. The other passes over a finished graph
(liveness, `can_reach`, the deadlock pass of a run up to symmetry with the predecessor lists
`explore/orbit/findings.rs` builds, the explicit partition, and the closure check's unpacked copy
of the stored states, `explore/closure.rs`), the lift, z3, and what N23 lists as not
charged of the engine are not charged, so a run's resident memory can pass the limit. This
is a statement of scope, not a guarantee, and
formal-verification.md, "Memory, state caps, and threads", says that runs were measured past the limit.
Evidence: for the scope, none beyond the reading of the code named above and the guide. That the
deadlock check finds the same deadlocks, traces and states by its sweeps as by the lists:
`core/tests/deadlock.rs::a_full_pool_reads_the_same_deadlocks_without_the_predecessors`, and
in a `shadow` build `Twin::LeaveSweeping`, which runs the sweeps beside the lists on every
deadlock check of a run's own moves that builds them.

## Value classes

<!-- derived-from ../cli-reference.md#value-classes -->
<!-- constrained-by #safety-cones -->

**Proposition A31.** Let `C` be a safety, entity or property cone. A
column `c` of `C` is *lumpable* when it is a column of an enumeration, a Bool or a nullable
marker (`Domain::Enum`, `NullableEnum`, `Bool`, `NullableBool`, `Nullable`: no Int column, key or
existence variable; `classes.rs::TransitionSystem::freely_written`), (W) it starts at base and every write of it is a `Choose`
with no `.when` and no numbers, a literal `Assign`, or a delete's reset to base, (R) every
read of it, in each guard, rule body and premise, and `after` post, is a literal atom on one
slot (`c = lit`, `c != lit`, `c in (lits)`), and no property, `can_reach` goal or other read of
a step reads it, and (S) no final step of a use case with an `after` assertion writes it.
Two values of `c` are equivalent when every atom on `c` gives them the same
truth value. Let `C'` be `C` with each `Choose` of a lumpable column cut to one value per class
it offers, base when it offers base (`classes.rs::TransitionSystem::value_classes`). `verify` runs `C'`
reduced by its independent sub-lifecycle (`reduce/mod.rs::TransitionSystem::reduced_cone_in`), whose
verdicts are those of `C'` by Theorem A8. Then:

1. the relation of states that agree outside the lumpable cells and hold equivalent values in
   them is a strong bisimulation between `C` and `C'` that keeps each step's action and binding
   and relates each initial state to itself;
2. every step of `C'` is a step of `C`, so `Reach(C') ⊆ Reach(C)`;
3. every rule and `after` assertion has the same verdict on `C` and `C'`, and a counterexample
   of `C'` is a run of `C`;
4. the state-model findings of an entity are the same on `C` and `C'` when no column of its state
   models is cut, and so is the verdict of an `always` property;
5. an `eventually` or `leads_to` has the same verdict on `C` and `C'`, under its own `.fair` use
   cases with or without `WF_vars(Next)`, when (L) each action that writes a cut column creates or
   deletes the row it writes, in `C`.

*Proof sketch.* Mechanized in `proofs/lean/RdraIsh/Lump.lean`: a literal atom on a lumpable cell gives
related states the same value (`Lump.atom_congr`, `Lump.eval_congr`, under `Classes.Reads`,
which is (R)); from related states a step of an action is matched by a step of the same action
of the cut system and the other way, to related successors (`Lump.step_congr`, under
`Act.Lumps`, which is (R) on the guard and (W) as `Eff.Lumps`, and `Cut`, one kept value per
offered class; Lean's action reads its guard on the pre-state only, and that a guard atom on the
successor, an arm condition or a condition on a created row, is an (R) atom related successors
satisfy alike is read from the code); hence (1)
(`Lump.bisim`), (2) (`Lump.sub`, `Lump.reach_sub`), and, for an invariant read as (R) asks,
(3) (`Lump.holds_iff`), which Lean states for invariants.

For an `after` assertion, (3) needs one more argument on paper. A strong bisimulation alone
can match a state change with a self-loop, which [D17](./semantics.md#d17) does not check.
By (S), on every cell the final step can write, the two sources agree exactly and so do the
two successors. All other cells stay unchanged in each step. Thus one step changes the state
iff the other does. They have the same action and binding, and (R) gives their successors the
same postcondition value. ∎ Read from the code: `classes.rs` checks (W) and (R) as the Lean
hypotheses state them, and `class_reads` excludes the writes of each such step from lumping
in **all** actions (S). Even a literal assignment can become a self-loop if a choice in an
earlier action loses the old value.

For (4), related states hold the same value in every column that is not cut, and an action's step
from one is matched by a step of the same action and binding from the other, a self-loop by a
step that may change a cut cell only. The findings of an entity `e` read no more than that:

- `NoWitness` asks whether a reachable state has a present slot at a value of a state-model column.
- `NeverRuns` and the `.when` arms ask whether an action takes a step, a self-loop included, with
  a given change of such a column (a `Choose` with a `.when` is not lumpable, by (W)).
- `Deadlock` asks whether a path from a state moves a slot off its value or deletes it, which
  bisimilar states answer alike. What blocks an exit is read off guard atoms, which related
  states satisfy alike.

An `always` reads one state at a time, and no column it reads is lumpable, so (1) gives it. ∎ on
paper, from (1). The trace of a deadlock is a run of `C` by (2), and may differ from the one `C`
prints in the value a cut column takes.

For (5), (1) maps each infinite behavior of one system to one of the other through related states,
with the same action and binding at each step. `WF_vars(A)` counts a step of `A` only when it
changes the state, and asks for one only where such a step is enabled. Without (L) the two sides
differ: a step that moves a cut column within one class and changes nothing else is a step in `C`
and a stutter in `C'`. By (L) a step that writes a cut column flips the existence of its row on both
sides, since a `New` parameter takes an absent slot and a deleted row does not come back in the
step. A step that writes no cut column changes the same cells on both sides. So matched steps
change the state on both sides or on neither, and enabledness agrees as each offered class keeps a
value. A behavior is fair in one iff its match is fair in the other, and the property reads no cut
column. ∎ on paper. That (L) is needed: `cli/tests/engine_corpus/classes_fair_edit.rdra`, whose
`leads_to` fails on `C` and would hold on `C'`
(`classes.rs::tests::a_class_cut_that_keeps_the_steps_keeps_a_fair_leads_to`).

*Use.* A `verify` that writes no TLA+ module (`Caps::class_cut`) runs `C'` in place of `C` on every
safety and entity cone and on the cone of an `always` (`ClassCut::Every`), and on the cone of an
`eventually` or `leads_to` with the columns (L) admits (`ClassCut::KeepingSteps`,
`cli/src/property_cone.rs::PropertyCone::under`). The count on the line is `C'`'s, and the line says
`after value classes`. The recheck of an unvouched counterexample and the bound escalation cut their
cones likewise. The cones of `stable`, `unchanged`, `precedes` and `can_reach`, the havoc
systems, the whole-model runs and the miner's runs keep every value. Under `-o` and `--with-tlc` `C`
runs whole, so that the native run and TLC's have one system; the system a plain `verify` runs is then
held to TLC only through this proposition and its twin.

*The retry.* Under `-o` and `--with-tlc`, `verify` runs `C'` last, on a safety cone every other
route leaves undecided before a violation: BFS stopped at a cap or the memory limit, and the havoc
split, the run up to symmetry, the recheck of an unvouched counterexample and the proof did not
decide it (`cli/src/verify/classes.rs::value_classes`, `classes.rs::TransitionSystem::value_classes_cone`).
`C'` goes to the symbolic engine first
(`classes.rs::TransitionSystem::from_set`), which decides it from its set when every check
holds and none is vacuous. Otherwise `C'` runs explicitly, stopped once every check fails, but only when it may
fit where the cone's run stopped: the engine counted it at no more states than that run
stored, or could not count it; a run the caps of `targets.rs::TransitionSystem::run_after_engine` stopped counts as one of the most
states explicit BFS can finish of `C'`. A count the engine's cost guard stops (`FromSet::Capped`)
runs explicitly under the caps of `targets.rs::guard_capped` first (up to the cost cap of 8,000,000 states, or less where its store would not fit):
a run that ends is the retry's run, and one those caps or the memory limit stop is dropped, after which the engine decides `C'` without the guard
(`classes.rs::TransitionSystem::from_set_past_room`), or `C'` runs explicitly as when the
engine could not count it. A retry that does not decide leaves the cone's verdict and line
as they were. The TLA+ module of the cone stays the cone's own.

*Evidence beyond the proof.* The `shadow` twin `value_classes` runs, for every system the rewrite
changes and that holds at most 200,000 states, `C` and `C'` explicitly to the end, unreduced: the
same violated checks, the same findings by name on every entity, the same verdict on every property
(an `eventually` or `leads_to` under `KeepingSteps` only, with and without `WF_vars(Next)`), and at
most the states of `C`. Beside it, the seven `classes_*` corpus cases. No test sends a retry past the caps
of `guard_capped`: `FromSet::Capped` and `from_set_past_room` are read from the code.

---

## Related work

- M. Abadi, L. Lamport. The existence of refinement mappings. *Theoretical Computer Science* 82(2):253–284,
  1991.
- M. C. Browne, E. M. Clarke, O. Grumberg. Characterizing finite Kripke structures in propositional
  temporal logic. *Theoretical Computer Science* 59(1–2):115–131, 1988.
- E. M. Clarke, O. Grumberg, S. Jha, Y. Lu, H. Veith. Counterexample-guided abstraction refinement. *CAV
  2000*, LNCS 1855, 154–169.
- R. De Nicola, F. Vaandrager. Three logics for branching bisimulation. *Journal of the ACM*
  42(2):458–487, 1995.
- J. F. Groote, F. Vaandrager. An efficient algorithm for branching bisimulation and stuttering
  equivalence. *ICALP 1990*, LNCS 443, 626–638.

---

## Threats to validity

- **Proofs about a reading of the code.** Every lemma models a Rust function by its doc comment
  and body. A function a proof reads only through its doc may differ from it. A function can behave differently through a callee that its proof does
  not name. The proofs rest on that reading; the tests and twins named with each result are
  the only check of it against the running code.
- **Syntactic over-approximations.** `Wr` lists a deleted entity's owners although D8 keeps them.
  This only adds actions and variables to cones and makes owners non-monotone; every proof above
  tolerates it, and a change that made `Wr` an under-approximation would break Lemma 2. Every
  build holds each write a step's effects make to it: `each_successor` writes the successor only through
  `explore/successor.rs::Successor`, which stops the run as a tool error on a write to a byte of a
  variable `action_writes` leaves out. A debug or `shadow` build also holds every whole step BFS's move path takes
  (`explore/moves.rs::TransitionSystem::step_at_with`; not the successors of the closure check and
  the scan, `::successors`, and not the `S` part a reduced cone's rise or class move writes, `reduce/mod.rs::Reduction::write`,
  which `Successor` does not check either) to it: `TransitionSystem::check_writes` panics when a step changes such a byte, so every debug
  test that explores and CI's shadow job (the `writes` twin, on the samples and the corpus)
  compare `Wr` with the steps they take. In a release build, that the successor starts as the
  pre-state and that `Successor` writes only what it checks is read, and a step no run takes is
  not checked.
- **Partition and Lemma 6.** See [claims inventory, A8](./claims.md#a-cones-of-influence-and-reductions).
- **Differential evidence compares implementations, not specifications.** The shadow twins
  compare two implementations of one definition and skip large inputs; a `shadow` build reports
  every skipped call, and the corpus harness fails a case on one except where
  `cli/tests/engine_corpus.rs::PAST_A_TWIN_CAP` names the run. The corpus and sample comparisons
  check agreement with TLC on the cones the code chooses; a soundness bug in the cone or the
  reduction that TLC's module shares (one `Reduction` value feeds both, A13) is invisible to
  them. `scripts/reduction-diff.py`, `core/tests/cone.rs`, `core/tests/reduce.rs`
  (`assert_reduction_exact_in` and the tests that call it),
  `cli/tests/engine_corpus.rs::a_reduced_wf_next_run_decides_what_the_unreduced_one_decides`,
  the havoc tests of A29 and the two value-classes twins of A31
  compare a reduced or restricted system with a less reduced one. Of these, only
  `scripts/reduction-diff.py` on main, where both of its runs pass `--with-tlc`, also has TLC
  check the unreduced cones, whose modules do not depend on the reduction; and
  `cli/tests/engine_corpus.rs::tlc_refinement_holds_on_every_reduced_cone_of_the_corpus` has TLC
  explore each reduced corpus cone unreduced and hold its steps to the reduced module (A8).
- **Hypotheses checked per trace and per cone.** See [Safety cones](#safety-cones).
- **Symmetry hypothesis (G6).** `Rule::AbsentOwner` enforces it for a guard's pre-state read
  through a `New` parameter, the one way a guard reaches an absent row; no sample or corpus cone
  fires the rule. For invariants, `after` assertions, properties and `can_reach` goals, which
  the rule does not scan, (G6) holds by the presence gates of their evaluators, whatever the
  predicate reads (Hypotheses, (G6)). That argument is a reading of the evaluators, tested on one
  built model (`explore/symmetry/g6.rs::reads_outside_guards_meet_no_absent_owner`); a new
  evaluator that read a predicate on an ungated binding would fall outside it, and no rule or
  run-time check would catch that.
- **Panics left in the lifts.** Every printed trace replays before it prints
  ([native.md, N16](./native.md#counterexamples-what-is-checked-before-printing)). What still
  panics in a release build on a lift's way, and the reason or assumption each panic rests on,
  is listed in the [claims inventory](./claims.md#panics-left-on-a-lifts-way).
- **Bounded results.** Everything here, escalation included, is a statement at a bound.
  `ok at n instances` at `β + 1` and `β + 2` adds two bounded results; it is not an induction.
