# Refinement between two models

<!-- derived-from ./semantics.md -->

This document describes main at `9206ab02`.

This document states and proves, in prose, the theory behind layered models: a protocol-level model `L`
refines a use-case-level model `H` under a refinement mapping, and what `H`'s verdicts then
say about `L`. `rdra-ish refines` checks the refinement of two models under a variable
projection, items 1 to 4 of [What an implementation must check](#what-an-implementation-must-check)
in their search form ([The implementation](#the-implementation)), and then reports which of
`H`'s state rules, `after` assertions and `always`, `stable`, `unchanged` and `precedes`
properties hold of `L` by R2, R3, R3a and R4a. With a variant it also checks items 5 and 6 and
reports which of `H`'s `eventually` and `leads_to` properties hold of `L` by R14′ and R15′.
With an invariant it checks item 4 in its local form (R6), with z3 for any number of rows (without
z3, or with `--bounded`, on the invariant's states at the bounds only), and with z3 reports which of `H`'s rules, proved by z3 for any number of rows too, hold of `L` for any
number of rows (Corollary R2∞). `verify` on `L` leaves to the refinement the checks of `L` that
are, as built, checks of `H` read through the projection, when the refinement holds at its
bounds and `H`'s search finds them holding ([Checks verify leaves to the refinement](#the-implementation),
`proofs/lean/RdraIsh/Deep/RefinesSkip.lean`).
The theorems are stated for any two labelled transition systems, so that the implementation
can cite them whatever the shape of its states.

Every result is proved in Lean 4, in `proofs/lean/RdraIsh/Refinement.lean` (the general
theory), `proofs/lean/RdraIsh/RefinementProj.lean` (the projection instance),
`proofs/lean/RdraIsh/RefinementOverlay.lean` (the overlay instance),
`proofs/lean/RdraIsh/RefinementExample.lean` (the `Place` example and a counter-example) and
`proofs/lean/RdraIsh/RefinementOverlayExample.lean` (an overlay that checks at the wrong
step), and each is listed in `proofs/lean/CheckAxioms.lean`. Code is cited as File.lean::name,
relative to `proofs/lean/RdraIsh/`; a name cited without a file is in the namespace
`Refinement`, `Refinement.Proj` for the projection instance, or `Refinement.Overlay` for the
overlay instance. Rust paths are relative to `crates/rdra-ish-core/src/lifecycle/` unless they
start with `cli/` (`crates/rdra-ish-cli/`), `core-root/` (`crates/rdra-ish-core/src/`) or
`core/` (`crates/rdra-ish-core/src/lifecycle/` itself, as in the claims inventory); `proofs/`,
`scripts/` and `crates/` are paths from the repository root, and a fixture named by its file
alone is in `crates/rdra-ish-cli/tests/fixtures/refines/`. Each result has a statement, its hypotheses, a proof (P-full: every
step is given), and its evidence.

## Contents

1. [The objects](#the-objects)
2. [What it means for rdra-ish](#what-it-means-for-rdra-ish)
3. [Reachability and safety](#reachability-and-safety)
4. [Traces](#traces)
5. [Transitivity](#transitivity)
6. [The local check](#the-local-check)
7. [Liveness under a variant](#liveness-under-a-variant)
8. [The projection instance](#the-projection-instance)
9. [The overlay instance](#the-overlay-instance)
10. [What transfers and what does not](#what-transfers-and-what-does-not)
11. [What an implementation must check](#what-an-implementation-must-check)
12. [The implementation](#the-implementation)
13. [The example](#the-example)
14. [Not proved, and future work](#not-proved-and-future-work)
15. [Open questions](#open-questions)

## The objects

**Systems.** A labelled transition system `M = (S, I, →)` has states `S`, initial states
`I ⊆ S` and steps `s →a t` labelled by actions (`LTS.lean::LTS`, D13 of
[semantics.md](./semantics.md)). `Reach(M)` is the set of states at the end of a finite trace
from `I` (`LTS.lean::LTS.Reach`, D14). The deep embedding gives each model `M` at bounds `β` such a
system, `Deep/LocalSound.lean::namedLts`, with states `Deep.State` and steps labelled by use-case
name, so every theorem below applies to two deep models.

**Step or stutter.** For `o ∈ Option(A)`, `s →o t` means `s →b t` when `o = some b` and
`t = s` when `o = none` (`StepOpt`).

**Refinement mapping.** `L = (S_L, I_L, →_L)` over labels `A_L`, `H = (S_H, I_H, →_H)` over
labels `A_H`, a state map `f : S_L → S_H` and a label map `g : A_L → Option(A_H)`. `g a = none`
declares `a` a stutter.

**Definition R (refinement).** `L ⊑_{f,g} H` (`Refines`) iff

- (R-init) `f(s) ∈ I_H` for every `s ∈ I_L`, and
- (R-step) for every step `s →a t` of `L`, `f(s) →_{g a} f(t)` in `H`: a step by `b` when
  `g a = some b`, and `f(t) = f(s)` when `g a = none`.

`L ⊑ʳ_{f,g} H` (`RefinesReach`) asks (R-step) only for `s ∈ Reach(L)`. A checker can only
establish this weaker form, so every theorem below assumes it. `Refines.toReach` gives it
from the strong form.

**Runs.** A run of `M` is a pair `(ρ, ℓ)` of a sequence of states `ρ : ℕ → S` and a sequence
of labels `ℓ : ℕ → Option(A)` with `ρ(0) ∈ I` and `ρ(n) →_{ℓ(n)} ρ(n+1)` for every `n`
(`Run`). The labels separate a stutter (`ℓ(n) = none`) from a step that loops
(`ρ(n) →b ρ(n)`); a behaviour in the sense of D14 (`Behaviour.lean::LTS.Behaviour`), a sequence
of states each equal to or a step from the one before, cannot. A run *progresses* when
`ℓ(n) ≠ none` for infinitely many `n` (`Progress`). Every run is a behaviour
(`Run.behaviour`), and every behaviour has labels that make it a run with a step at every
index where its state changes (`Refinement.lean::run_of_behaviour`).

**Leads-to.** `ρ` violates `□(p ⇒ ◇q)` when some `i` has `p(ρ(i))` and no `j ≥ i` has
`q(ρ(j))` (`Behaviour.lean::Violates`, D21 at a fixed binding). Under a fairness condition
`F` on behaviours, `M ⊨_F □(p ⇒ ◇q)` when no behaviour of `M` that meets `F` violates it
(`Behaviour.lean::LTS.LiveHolds`).

## What it means for rdra-ish

`H` is the use-case-level model: `Order: Draft → Placed` is one step of the use case `Place`.
`L` is the protocol model that implements it: a request, a wait, an acknowledgement. `f`
reads `H`'s columns off `L`'s rows, and `g` names, for each use case of `L`, the use case of
`H` it completes, or `stutter`. For the order, `SendPlace` and `SendConfirm` are
stutters, `RecvPlaceAck` maps to `Place` and `RecvConfirmOk` to `Confirm`.

The point of the split is to check each level once. `verify` decides `H`'s rules on the small
model (A); a refinement check decides `L ⊑ʳ_{f,g} H` (B), and for liveness a
variant (C). The theorems below turn (A), (B) and (C) into verdicts about `L`, so `L` need not
be explored against `H`'s rules again.

Two existing results are instances. The local check (`Deep/Local3Sound.lean::check3_iso`,
`Deep/LocalSReach.lean::checkS_iso`;
[local-check-two-rows.md](./local-check-two-rows.md), [local-check-splits.md](./local-check-splits.md)) relates a built system to its model step for step under
an encoding: a refinement with an injective `f` and no stutters. A cone (Lemma 2 of
[cones.md](./cones.md)) maps the steps outside the cone to stutters under the projection
`π_W`.

## Reachability and safety

**Theorem R1 (reachability; `Refinement.lean::reach_map`).** If `L ⊑ʳ_{f,g} H` then
`f(Reach(L)) ⊆ Reach(H)`.

*Hypotheses.* (R-init), and (R-step) on `Reach(L)`.

*Proof.* Induction on the derivation of `s ∈ Reach(L)`. If `s ∈ I_L`, `f(s) ∈ I_H ⊆ Reach(H)`
by (R-init). If `s ∈ Reach(L)` and `s →a t`, then `f(s) ∈ Reach(H)` by induction, and (R-step)
gives `f(s) →_{g a} f(t)`. For `g a = some b` this is a step of `H` from a reachable state, so
`f(t) ∈ Reach(H)`; for `g a = none`, `f(t) = f(s)` (`stepOpt_reach`). ∎

**Theorem R2 (safety transfer; `Refinement.lean::holds_map`).** If `L ⊑ʳ_{f,g} H` and the
state predicate `P` holds on `Reach(H)`, then `P ∘ f` holds on `Reach(L)`.

*Proof.* For `s ∈ Reach(L)`, `f(s) ∈ Reach(H)` by R1, so `P(f(s))`. ∎

So every state rule of `H` (D16) holds of `L` read through `f`: `L ⊨ P ∘ f`, written
`L ⊨ f⁻¹(P)`.

**Theorem R3 (step predicates; `Refinement.lean::stepHolds_map`,
`Refinement.lean::stepHolds_map_refl`).** Let `L ⊑ʳ_{f,g} H`.

1. If `Q(x, b, y)` holds for every step `x →b y` of `H` with `x ∈ Reach(H)`, then
   `Q(f(s), b, f(t))` holds for every step `s →a t` of `L` with `s ∈ Reach(L)` and
   `g a = some b`.
2. If `Q(x, y)` holds for every step `x →b y` of `H` from `Reach(H)`, and `Q(x, x)` for every
   `x ∈ Reach(H)`, then `Q(f(s), f(t))` holds for every step `s →a t` of `L` from `Reach(L)`,
   stutters included.

*Proof.* Take `s ∈ Reach(L)` and `s →a t`. (R-step) gives `f(s) →_{g a} f(t)`, and
`f(s) ∈ Reach(H)` by R1. If `g a = some b`, this is a step of `H` from a reachable state, and
the hypothesis on `H` gives both conclusions. If `g a = none` (case 2 only), `f(t) = f(s)` and
`Q(f(s), f(s))` holds by the second hypothesis. ∎

**Corollary R3a (`after`; `Refinement.lean::after_map`).** If `after(b).assert(ψ)` holds on
`H` (D17: `ψ(y)` for every step `x →b y` with `x ∈ Reach(H)` and `y ≠ x`), then for every step
`s →a t` of `L` from `Reach(L)` with `g a = some b` and `f(t) ≠ f(s)`, `ψ(f(t))`.

*Proof.* R3.1 with `Q(x, b', y) := b' = b ⇒ y ≠ x ⇒ ψ(y)`. ∎

The `after` assertion lands on the use cases of `L` that `g` maps to `b`, read through `f`.
It says nothing about a step of `L` whose image does not change (`f(t) = f(s)`), just as D17
says nothing about a step of `H` that does not change the state.

## Traces

A finite trace `s →a₁ … →aₙ t` of `M` is `Trace M s [a₁, …, aₙ] t` (`Trace`). For a list
`as`, `filterMap g as` is the list of the `b` with `g a = some b`, in order: the labels with
the stutters removed.

**Theorem R4 (traces; `Refinement.lean::trace_map`, `Refinement.lean::trace_map_init`).** If
`L ⊑ʳ_{f,g} H`, `s ∈ Reach(L)` and `Trace L s as t`, then `Trace H f(s) (filterMap g as) f(t)`.
If moreover `s ∈ I_L`, then `f(s) ∈ I_H`.

*Proof.* Induction on the trace, carrying `s ∈ Reach(L)`. The empty trace maps to the empty
trace. For `s →a u` followed by `Trace L u as t`: `u ∈ Reach(L)`, so by induction
`Trace H f(u) (filterMap g as) f(t)`. If `g a = none`, `filterMap g (a :: as) = filterMap g as`
and `f(u) = f(s)`, so the same trace starts at `f(s)`. If `g a = some b`,
`filterMap g (a :: as) = b :: filterMap g as`, and `f(s) →b f(u)` by (R-step) prepends to it.
The second sentence is (R-init). ∎

A counterexample trace of `H` thus has a counterpart in `L` only in the other direction: every
trace of `L` has an image in `H`, not every trace of `H` a preimage in `L`.

**Corollary R4a (`precedes`; `Refinement.lean::pathWithin_map`,
`Refinement.lean::precedes_map`).** Let `L ⊑ʳ_{f,g} H`, and let no finite trace of `H` from an
initial state whose states all fail `A` end in a state of `B` (D19's `precedes(p, q)` per
binding, with `A = trig ∧ p` and `B = trig ∧ q`). Then no finite trace of `L` from an initial
state whose states all fail `A ∘ f` ends in a state of `B ∘ f`.

*Proof.* Take such a trace `s₀ → … → s` of `L`. Its image, with the steps of stutters removed,
is a trace of `H` from `f(s₀) ∈ I_H` (R-init) to `f(s)` (as in R4), and each of its states is
the image of a state of the trace, so it fails `A`. By the hypothesis `f(s)` is not in `B`.
`pathWithin_map` is the induction: a stutter `s →a u` has `f(u) = f(s)` and adds nothing, a
mapped step adds the step `f(s) →b f(u)` of `H`. ∎

## Transitivity

**Theorem R5 (`Refinement.lean::Refines.trans`, `Refinement.lean::RefinesReach.trans`).** If
`L ⊑_{f,g} M` and `M ⊑_{f',g'} H`, then `L ⊑_{f'∘f, g''} H` with
`g''(a) = g(a) >>= g'` (`some b ↦ g'(b)`, `none ↦ none`). The same holds for `⊑ʳ`.

*Proof.* (R-init): `s ∈ I_L ⇒ f(s) ∈ I_M ⇒ f'(f(s)) ∈ I_H`. (R-step), for `s →a t` in `L`
(`stepOpt_comp`): if `g a = none`, then `f(t) = f(s)`, so `f'(f(t)) = f'(f(s))` and
`g''(a) = none`. If `g a = some b`, then `f(s) →b f(t)` in `M`, and (R-step) of the second
refinement gives `f'(f(s)) →_{g' b} f'(f(t))`, with `g' b = g''(a)`. For `⊑ʳ` the second
refinement is applied at `f(s)`, which is in `Reach(M)` by R1 of the first. ∎

A stutter at either level is a stutter of the composite. A chain of three models (business,
protocol, transport) can be checked one link at a time.

## The local check

(R-step) quantifies over `Reach(L)`. An implementation can compute it by a search of `L`, or
replace it by a user-given inductive invariant, which makes the check local per action in the
style of `Deep/Local2.lean::check2`.

**Theorem R6 (local check; `Refinement.lean::refinesReach_of_inv`).** Let `I ⊆ S_L` with

1. `I_L ⊆ I`,
2. `s ∈ I ∧ s →a t ⇒ t ∈ I`,
3. (R-init), and
4. `f(s) →_{g a} f(t)` for every step `s →a t` with `s ∈ I`.

Then `L ⊑ʳ_{f,g} H`.

*Proof.* By (1) and (2), induction on `Reach(L)` gives `Reach(L) ⊆ I`. So (4) covers every
step from `Reach(L)`, which with (3) is `⊑ʳ`. ∎

**Theorem R6a (completeness; `Refinement.lean::refinesReach_iff_inv`).** `L ⊑ʳ_{f,g} H` iff
(R-init) holds and some `I` meets (1), (2) and (4).

*Proof.* `⇐` is R6. `⇒`: take `I = Reach(L)`, which meets (1) and (2) by the definition of
`Reach`, and (4) is (R-step) on `Reach(L)`. ∎

So a BFS of `L` that checks (R-step) on each explored step is the check of R6 with the least
`I`, and no inductive invariant can succeed where it fails. The converse fails: an inductive
`I` larger than `Reach(L)` may hold a state from which (4) fails, where the search, which
reads only `Reach(L)`, passes. That is the incompleteness of a given invariant, not a fault of
either check; a stronger `I` closes it.

**Corollary R6b (safety through an invariant; `Refinement.lean::holds_of_inv`,
`::reach_of_inv`).** With `I` as in R6, `Reach(L) ⊆ I`, and a state predicate `P` that holds on
`Reach(H)` holds as `P ∘ f` on `Reach(L)`.

*Proof.* The first is the induction in the proof of R6. The second is R6, then R2. ∎

**Corollary R2∞ (every bound; `Refinement.lean::holds_map_family`,
`RefinementProj.lean::holds_proj_family`).** Let `L_b` and `H_b` be families of systems indexed
by a set `B` of bounds (slot counts per entity, an Int range), with maps `f_b` and one `g`, and
`P_b` a state predicate of `H_b` for each `b`. If `L_b ⊑ʳ_{f_b,g} H_b` and `P_b` holds on
`Reach(H_b)` for every `b ∈ B`, then `P_b ∘ f_b` holds on `Reach(L_b)` for every `b ∈ B`. In the
projection instance the hypothesis on `L_b` is that of P1 at each `b`, with an invariant `I_b`.

*Proof.* R2 at each `b`. ∎

The two hypotheses must hold at the same bounds. A search of `L` gives the first at the bounds
it ran at only, so a rule of `H` proved for any number of rows (z3.md, Theorem 1) transfers by a
search only at those bounds. A proof of R6's conditions for any number of rows, which an SMT
encoding whose rows are unbounded gives (z3.md, Proposition 2), gives the first for every slot
count, and the composition then holds for every slot count.

## Liveness under a variant

Safety needs only (A) and (B). Liveness needs more: `L` could take stutters forever, and its
image would then stand still in `H`, which `H`'s liveness verdict may not cover.

**Definition V (variant; `Variant`).** `v : S_L → ℕ` is a variant of `L` for `g` when
`v(t) < v(s)` for every step `s →a t` with `s ∈ Reach(L)` and `g a = none`. Since `v` takes
values in ℕ, it never goes below zero.

**Lemma R7 (images of behaviours and runs; `Refinement.lean::behaviour_map`,
`Refinement.lean::run_map`).** If `L ⊑ʳ_{f,g} H`, the image `f ∘ ρ` of a behaviour `ρ` of `L`
is a behaviour of `H`, and the image `(f ∘ ρ, n ↦ ℓ(n) >>= g)` of a run `(ρ, ℓ)` of `L` is a
run of `H`.

*Proof.* `f(ρ(0)) ∈ I_H` by (R-init). Every `ρ(n)` is in `Reach(L)` (`Run.reach`,
`LTS.Behaviour.reach` of `Behaviour.lean`). At index `n`, a stutter `ρ(n+1) = ρ(n)` maps to a stutter. A step
`ρ(n) →a ρ(n+1)` maps by (R-step) to `f(ρ(n)) →_{g a} f(ρ(n+1))`: a step of `H` by `b` when
`g a = some b`, and a stutter when `g a = none`. ∎

**Lemma R8 (no infinite descent; `Refinement.lean::no_descent`).** No `u : ℕ → ℕ` has, for
some `N`, `u(m+1) ≤ u(m)` for every `m ≥ N`, and `u(m+1) < u(m)` for infinitely many `m`.

*Proof.* From `m ≥ n ≥ N`, `u(m) ≤ u(n)` by induction on `m - n`. Show by induction on `c`
that no `n ≥ N` has `u(n) ≤ c`; `c = u(N)` and `n = N` then give the contradiction. Given
`n ≥ N` with `u(n) ≤ c`, pick `m ≥ n` with `u(m+1) < u(m) ≤ u(n) ≤ c`. If `c = 0`, this is
impossible. Otherwise `u(m+1) ≤ c - 1` with `m + 1 ≥ N`, which the induction hypothesis
rules out. ∎

**Theorem R9 (progress; `Refinement.lean::progress_map`).** If `v` is a variant of `L` for
`g` and `(ρ, ℓ)` is a progressing run of `L`, its image run `(f ∘ ρ, ℓ >>= g)` progresses.

*Proof.* Suppose not. Then there is `N` with `ℓ(m) >>= g = none` for every `m ≥ N`. Let
`u(m) = v(ρ(m))`. For `m ≥ N`, either `ℓ(m) = none` and `ρ(m+1) = ρ(m)`, so
`u(m+1) = u(m)`; or `ℓ(m) = some a` with `g a = none`, a step from `ρ(m) ∈ Reach(L)`, so
`u(m+1) < u(m)` by Definition V. Since `(ρ, ℓ)` progresses, the second case occurs at
infinitely many `m ≥ N`. This contradicts R8. ∎

**Lemma R10 (removing the stutters; `Refinement.lean::compress`,
`Refinement.lean::violates_compress`).** Every progressing run `(ρ, ℓ)` of `M` has a run
`(ρ', ℓ')` of `M` with `ℓ'(k) ≠ none` for every `k` such that every `i` has a `k` with
`ρ'(k) = ρ(i)` and, for every `k' ≥ k`, some `j ≥ i` with `ρ'(k') = ρ(j)`. Hence if `ρ`
violates `□(p ⇒ ◇q)`, so does `ρ'`.

*Proof.* Let `idx(k)` be the `k`-th index with `ℓ(idx(k)) ≠ none`: `idx(0)` is the least such
index, and `idx(k+1)` the least such index above `idx(k)` (`stepIdx`; the least index exists
because the run progresses, and `firstSome` finds it by a bounded search up from the start).
Set `ρ'(k) = ρ(idx(k))` and `ℓ'(k) = ℓ(idx(k))`. Let `start(0) = 0` and
`start(k+1) = idx(k) + 1` (`segStart`). Every label in `[start(k), idx(k))` is `none`, so `ρ`
is constant on `[start(k), idx(k)]` (`Run.const`).

- `ρ'(0) = ρ(idx(0)) = ρ(0) ∈ I`.
- `ρ(idx(k)) →_{ℓ(idx(k))} ρ(idx(k) + 1) = ρ(start(k+1)) = ρ(idx(k+1))`, which is the step of
  `(ρ', ℓ')` at `k`.
- `idx` is increasing, and the segments `[start(k), idx(k)]` cover ℕ: by induction on `i`,
  `0 ∈ [start(0), idx(0)]`, and if `i ∈ [start(k), idx(k)]` then `i + 1` is in the same
  segment or, when `i = idx(k)`, in `[start(k+1), idx(k+1)]` (`seg_cover`). For `i` in
  segment `k`, `ρ'(k) = ρ(idx(k)) = ρ(i)`, and for `k' ≥ k`, `ρ'(k') = ρ(idx(k'))` with
  `idx(k') ≥ idx(k) ≥ i`.

For the last sentence: if `p(ρ(i))` and no `j ≥ i` has `q(ρ(j))`, take `k` as above. Then
`p(ρ'(k))`, and every `ρ'(k')` with `k' ≥ k` is some `ρ(j)` with `j ≥ i`, so not `q`. ∎

**Theorem R11 (infinite behaviours; `Refinement.lean::infinite_map`).** If `L ⊑ʳ_{f,g} H` and
`v` is a variant, every progressing run of `L` maps to a run of `H` with a step at every index
that visits the images of `L`'s states in order, in the sense of R10.

*Proof.* R7, then R9, then R10 on the image run. ∎

**Theorem R12 (leads-to transfer; `Refinement.lean::leadsTo_map`).** Let `L ⊑ʳ_{f,g} H`, `v` a
variant, and suppose no run of `H` with a step at every index violates `□(p ⇒ ◇q)`. Then no
progressing run of `L` violates `□(p ∘ f ⇒ ◇(q ∘ f))`.

*Proof.* A violation by `ρ` is a violation of `p, q` by `f ∘ ρ`. R11 gives the run `ρ'` of
`H`, and R10 turns the violation by `f ∘ ρ` into one by `ρ'`, against the hypothesis. ∎

R12 asks `H`'s property of every infinite run of `H`, with no fairness. The temporal verdicts
of rdra-ish are under fairness (D20, D21), so the next three results carry fairness.

**Theorem R13 (fairness by hand; `Refinement.lean::liveHolds_map`).** If `L ⊑ʳ_{f,g} H`, and
`f ∘ ρ` meets `F_H` for every behaviour `ρ` of `L` that meets `F_L`, then
`H ⊨_{F_H} □(p ⇒ ◇q)` gives `L ⊨_{F_L} □(p ∘ f ⇒ ◇(q ∘ f))`.

*Proof.* A behaviour `ρ` of `L` that meets `F_L` and violates the property on `L` has the image
`f ∘ ρ`, a behaviour of `H` (R7) that meets `F_H` and violates `□(p ⇒ ◇q)`. ∎

**Theorem R14 (`WF_vars(Next)` of `H`; `Refinement.lean::wfNext_map`,
`Refinement.lean::leadsTo_map_wf`).** Let `L ⊑ʳ_{f,g} H`, `v` a variant, and suppose `H` has
no self-loop from a reachable state (`x →b y`, `x ∈ Reach(H)` imply `y ≠ x`; `NoSelfLoop`).
Then the image of every behaviour of `L` that changes state infinitely often meets
`WF_vars(Next)` of `H`. So `H ⊨_{WF} □(p ⇒ ◇q)` gives `□(p ∘ f ⇒ ◇(q ∘ f))` on every
behaviour of `L` that changes state infinitely often.

*Proof.* Label the behaviour as a run (`run_of_behaviour`). It progresses, since every index
where the state changes is a step. By R9 the image run takes infinitely many steps of `H`,
each from a reachable state, so each changes the image's state. A sequence that changes state
infinitely often meets `WF_vars(Next)`, whose conclusion is exactly that. The second sentence
is R13 with `F_L` "changes infinitely often" and `F_H = WF_vars(Next)`. ∎

**Theorem R15 (`WF_vars(Next)` on both sides; `Refinement.lean::leadsTo_map_wfNext`).** Add
to R14 that `L` deadlocks only where `H` does: for `s ∈ Reach(L)`, if some step leaves `f(s)`
for another state of `H`, some step leaves `s` for another state of `L` (`Behaviour.lean::LTS.Moves`). Then
`H ⊨_{WF} □(p ⇒ ◇q)` gives `L ⊨_{WF} □(p ∘ f ⇒ ◇(q ∘ f))`, each side under its own
`WF_vars(Next)`.

*Proof.* By R13 it suffices that the image of a behaviour `ρ` of `L` under `WF_vars(Next)`
meets `WF_vars(Next)` of `H`. If `ρ` changes state infinitely often, this is R14. Otherwise
`ρ` is constant from some `n` on (`const_of_stutter` of `Behaviour.lean`), and by
`Behaviour.lean::LTS.wfNext_iff` on `L`, no step
leaves `ρ(n)`. `ρ(n) ∈ Reach(L)`, so by the deadlock condition no step leaves `f(ρ(n))`. The
image is constant at `f(ρ(n))` from `n` on, and by `wfNext_iff` on `H` it meets
`WF_vars(Next)`. ∎

R14 and R15 read a behaviour, a sequence of states, so a step of `L` that changes nothing
plays no part in them: a behaviour reads it as a stutter, `ρ(n+1) = ρ(n)`. Their
hypotheses can therefore be asked of the steps that change `L`'s state only, which is the form a
search of `L` decides without a search of `H`.

**Definition V′ (`VariantCh`, `ImageMoves`).** `v : S_L → ℕ` is a *variant on the changing
steps* when `v(t) < v(s)` for every step `s →a t` with `s ∈ Reach(L)`, `t ≠ s` and
`g a = none`. The mapped steps *move the image* when `f(t) ≠ f(s)` for every step `s →a t`
with `s ∈ Reach(L)`, `t ≠ s` and `g a = some b`.

A variant is a variant on the changing steps (`Variant.ch`). If `L ⊑ʳ_{f,g} H` and `H` has no
self-loop from a reachable state, the mapped steps move the image (`imageMoves_of_noSelfLoop`):
such a step is a step `f(s) →b f(t)` of `H` from `f(s) ∈ Reach(H)` (R-step, R1). The converse
fails: a self-loop of `H` that no step of `L` maps to, or one that `L` maps only a step that
changes nothing to, does not stop the mapped steps from moving the image. And a stutter of `L`
that changes nothing, such as a use case that writes the value a column holds, has no variant
in the sense of Definition V, and needs none in that of V′.

**Lemma R14a (changes of the image; `Refinement.lean::changes_map`).** If `v` is a variant on the
changing steps and the mapped steps move the image, the image `f ∘ ρ` of a behaviour `ρ` of `L`
that changes state infinitely often changes state infinitely often.

*Proof.* Suppose not: from some `N` on, `f(ρ(m+1)) = f(ρ(m))`. Let `u(m) = v(ρ(m))`. For
`m ≥ N`, either `ρ(m+1) = ρ(m)` and `u(m+1) = u(m)`, or `ρ(m+1) ≠ ρ(m)` and `ρ(m) →a ρ(m+1)`
for some `a` with `ρ(m) ∈ Reach(L)` (`LTS.Behaviour.reach` of `Behaviour.lean`). In the second case, a
step that changes the state, `g a = some b` is impossible, since the
mapped steps move the image and the image stands still; so `g a = none`, and `u(m+1) < u(m)`.
`ρ` changes state at infinitely many `m ≥ N`, so `u` falls infinitely often and never rises
from `N` on, against R8. ∎

**Theorem R14′ (`Refinement.lean::wfNext_map_ch`, `Refinement.lean::leadsTo_map_ch`).** Let
`L ⊑ʳ_{f,g} H`, `v` a variant on the changing steps, and let the mapped steps move the image.
Then the image of every behaviour of `L` that changes state infinitely often meets
`WF_vars(Next)` of `H`, and `H ⊨_{WF} □(p ⇒ ◇q)` gives `□(p ∘ f ⇒ ◇(q ∘ f))` on every such
behaviour of `L`.

*Proof.* The image changes state infinitely often by R14a, which is the conclusion of
`WF_vars(Next)`. The second sentence is R13 with `F_L` "changes infinitely often" and
`F_H = WF_vars(Next)`. ∎

**Theorem R15′ (`Refinement.lean::leadsTo_map_wfNext_ch`).** Add to R14′ that `L` deadlocks
only where `H` does, as in R15. Then `H ⊨_{WF} □(p ⇒ ◇q)` gives
`L ⊨_{WF} □(p ∘ f ⇒ ◇(q ∘ f))`.

*Proof.* R15's, with R14′ in place of R14 for a behaviour that changes state infinitely
often. ∎

By `Variant.ch` and `imageMoves_of_noSelfLoop`, R14′ and R15′ give R14 and R15. They are the
forms `rdra-ish refines` checks.

## The projection instance

`rdra-ish refines` allows only projections: `L`'s state is a valuation over a
superset of `H`'s variables, and `f` drops `L`'s extra variables. Then (R-step) splits into a
condition per action.

**The action model** (`RefinementProj.lean::ActSys`). A system is given by an initial
predicate on valuations `V → Val`, and for each action `a` a guard `guard(a)` and an effect
`eff(a) : (V → Val) → (V → Val)`, with `s →a t` iff `guard(a)(s)` and `t = eff(a)(s)`
(`ActSys.lts`). A binding of parameters or a nondeterministic choice is part of the label, so
the effect is a function. This is the shape of the action model of `Actions.lean`, defined
apart from it.

**The projection.** `ι : V_H → V_L` names each variable of `H` as one of `L`, and
`π(s) = s ∘ ι` (`proj`).

**Definition P (per-action conditions; `ActOk`).** For an action `a` of `L` and a set of
states `I`:

- (a) if `g a = some b`: for every `s ∈ I` with `guard_L(a)(s)`, `guard_H(b)(π(s))` holds, and
  `π(eff_L(a)(s)) = eff_H(b)(π(s))`: the guard of `a` implies the guard of `b`, and `a`'s
  effect on `H`'s variables is `b`'s effect;
- (b) if `g a = none`: for every `s ∈ I` with `guard_L(a)(s)`, `π(eff_L(a)(s)) = π(s)`: `a`
  writes no variable of `H`.

**Theorem P1 (`RefinementProj.lean::refinesReach_proj`, `RefinementProj.lean::refines_proj`).**
If `π(I_L) ⊆ I_H`, `I_L ⊆ I`, `I` is closed under every action
(`s ∈ I ∧ guard(a)(s) ⇒ eff(a)(s) ∈ I`), and (a) and (b) hold for every action, then
`L ⊑ʳ_{π,g} H`. With `I` everything, `L ⊑_{π,g} H`.

*Proof.* R6 with this `I`. For a step `s →a t` with `s ∈ I`, `t = eff_L(a)(s)` and
`guard_L(a)(s)`. If `g a = some b`, (a) gives `guard_H(b)(π(s))` and
`π(t) = eff_H(b)(π(s))`, which is the step `π(s) →b π(t)` of `H`. If `g a = none`, (b) gives
`π(t) = π(s)`. ∎

**Lemma P2 ((b) from the write set; `RefinementProj.lean::silent_of_frame`).** If every action
`a` keeps every variable outside a write set `wr(a)` (`Frame`), an action whose write set
holds no `ι(x)` meets (b) on every state.

*Proof.* For each `x ∈ V_H`, `ι(x) ∉ wr(a)`, so `eff(a)(s)(ι(x)) = s(ι(x))`. ∎

(b) is thus a syntactic check on the write set the build already computes. (a) compares two
effects on `H`'s variables and implies one guard by another; for effects that assign
expressions and guards that are conjunctions of atoms, both are syntactic too when `a`'s
assignments to `H`'s variables are `b`'s and `a`'s guard contains `b`'s conjuncts.

**Lemma P3 (the variant per action; `RefinementProj.lean::variant_of_actions`).** If `I` is
as in P1 and `v(eff(a)(s)) < v(s)` for every action `a` with `g a = none` and every `s ∈ I`
with `guard(a)(s)`, then `v` is a variant of `L` for `g`.

*Proof.* `Reach(L) ⊆ I` by induction, and a step `s →a t` is `t = eff(a)(s)` under
`guard(a)(s)`. ∎

## The overlay instance

An overlay is a lower model `L` elaborated from an upper model `H` and a delta: `L` has `H`'s
variables and the delta's, and each of its actions is inherited from `H`, commits a use case of
`H`, or writes only the delta (D2 to D4 and D11 of the
[layered-lifecycles design](../design/layered-lifecycles.md#decisions)). This section proves that an
`L` whose actions have those roles refines `H` under the projection onto `H`'s variables when
one condition holds: on the reachable states, a commit step is enabled only where the use case
it commits is. The roles (Definition O) are hypotheses of the theorems, and the Rust code does
not guarantee them. D4 is a syntactic check over the nine predicates that write a column or a
row, and a use case of `H` that `H` has no action for is a stutter of `L`, whatever it writes
there. The soundness of the tool's verdict does not rest on the roles: `rdra-ish refines`
compares every step of `L`, inherited ones included, with the steps of `H` (R-step), as it
compares any pair, and a stutter is compared too unless its write set misses `H`'s variables
(P2). The roles explain why only commit steps can fail, and the tool checks every step
regardless. The theorems are about action systems in the shape of the previous section. They
say nothing of how a tool elaborates `L` from a delta.

**The construction.** `H` is an action system over `V_H`. `L` is an action system over
`V_H ⊔ D`, where `D` holds the delta variables, with `ι = inl` and `π(s) = s ∘ inl`, which
drops `D` (`proj Sum.inl`). Each action `a` of `L` has a role (`RefinementOverlay.lean::Role`),
and the label map is `g(a) = target(role(a))` (`RefinementOverlay.lean::Role.target`):

- `inherited(b)`: `a` stands for the action `b` of `H`, and `g(a) = some b`;
- `commit(u)`: `a` commits the use case `u` of `H`, and `g(a) = some u`;
- `stutter`: `g(a) = none`.

**Definition O (the role conditions; `RefinementOverlay.lean::RoleOk`).** For an action `a`
of `L`, with a write set `wr` that bounds `L`'s effects (`Frame`, P2):

- (i) `role(a) = inherited(b)`: for every state `s`, `guard_L(a)(s)` implies
  `guard_H(b)(π(s))` (the upper guard is kept, and `a` may add conjuncts), and
  `π(eff_L(a)(s)) = eff_H(b)(π(s))` (the effect on `H`'s variables is `b`'s; extra writes
  touch `D` only);
- (ii) `role(a) = commit(u)`: for every state `s`, `π(eff_L(a)(s)) = eff_H(u)(π(s))`. Nothing
  is asked of its guard;
- (iii) `role(a) = stutter`: `wr(a)` holds no `inl(x)`.

**Lemma O1 (the per-action condition without an invariant;
`RefinementOverlay.lean::actOk_inherited`, `RefinementOverlay.lean::actOk_stutter`,
`RefinementOverlay.lean::actOk_commit_iff`).** Let `I` be any set of states.

- An action with (i) meets (a) of Definition P on `I`, and an action with (iii) meets (b),
  whatever `I` is, even when it is every state.
- For an action with (ii), (a) holds on `I` if and only if
  `∀ s ∈ I. guard_L(a)(s) ⇒ guard_H(u)(π(s))`.

*Proof.* (i): (a) asks `guard_H(b)(π(s))`, which (i) gives from `guard_L(a)(s)`, and the effect
equation, which (i) states. (iii): P2, with `Frame`. (ii): (a) is the conjunction of the guard
implication and the effect equation, and (ii) gives the second on every state. ∎

The guard of a commit is the one thing Definition O leaves free: an inherited action keeps
the upper guard by (i), and a stutter has no image to compare.

**Theorem O2 (soundness of an overlay; `RefinementOverlay.lean::refinesReach_overlay`,
`RefinementOverlay.lean::refines_overlay`).** Suppose every action of `L` meets Definition O,
`π(I_L) ⊆ I_H`, `I_L ⊆ I`, `I` is closed under every action of `L`, and

> (C) for every commit `C` with `role(C) = commit(U)`, every `s ∈ I` with `guard_L(C)(s)`
> has `guard_H(U)(π(s))`.

Then `L ⊑ʳ_{π,g} H`. If (C) holds on every state, `L ⊑_{π,g} H`.

*Proof.* By O1, (a) and (b) hold on `I` for every action: for an inherited action and a
stutter by (i) and (iii) alone, for a commit by (C). P1 gives the refinement, and with `I`
every state, `Refines`. ∎

`I` has two uses. It is the set on which (C) is asked, and it must be closed under every
action of `L`, the inherited ones with their extra guards and the delta steps included. A
delta variable a commit reads, such as a request flag, enters (C) only through `I`.

**Corollary O3 (transfer; `RefinementOverlay.lean::holds_overlay`).** Under the hypotheses of
O2, a state predicate `P` of `H` that holds on `Reach(H)` holds, read through `π`, on
`Reach(L)`.

*Proof.* O2 and R2. ∎

**Lemma O4 (the guard condition is necessary;
`RefinementOverlay.lean::commit_guard_of_refinesReach`).** If `L ⊑ʳ_{π,g} H`,
`role(C) = commit(U)`, `s ∈ Reach(L)` and `guard_L(C)(s)`, then `guard_H(U)(π(s))`.

*Proof.* The step `s →C eff_L(C)(s)` is a step of `L` from a reachable state, so by (R-step)
`π(s) →U π(eff_L(C)(s))` is a step of `H`, and it has `guard_H(U)(π(s))`. ∎

**Theorem O5 (the one obligation; `RefinementOverlay.lean::refinesReach_overlay_iff`).** If
every action of `L` meets Definition O, then `L ⊑ʳ_{π,g} H` if and only if `π(I_L) ⊆ I_H` and
(C) holds with `I = Reach(L)`.

*Proof.* O4 gives (C) for `Reach(L)`. Conversely `Reach(L)` is closed under every action and
holds `I_L`, so O2 applies with it. ∎

So (C) on an inductive `I` is sufficient, and on `Reach(L)` it is exact: for an overlay, the
refinement holds exactly when the commits' guards imply the guards of the use cases they
commit, on the reachable states. A checker needs one implication of guards per commit, on the
states of an invariant it can establish.

**What the condition rules out** (`RefinementOverlayExample.lean`). Let `H` have a session
(out, signed in) and a post (draft, published), with `publish` enabled only while signed in.
Let `L` add a request flag and the actions `send` (a stutter, enabled while signed in, that
sets the flag) and `handle` (a commit of `publish`, enabled while the flag is set, that
publishes). Every action meets Definition O, and the effect of `handle` is `publish`'s. The
session can end between the two steps (`signIn`, `send`, `signOut`, `handle`), so `handle` is
enabled where `publish` is not, and `RefinementOverlayExample.lean::toctou_not_refines` shows `L` does not refine `H`: a check
made at the send and not at the commit does not carry. With the session read again in
`handle`, (C) holds on every state and `RefinementOverlayExample.lean::good_refines` gives `L ⊑ H`.

**Hiding.** In `L` the only actions that stand for `u` are its commits: `L` does not keep the
atomic use case `u` that the commit implements (D2). This is a property of how `L` is built,
and no hypothesis of O2 to O5. It decides what the refinement says: were `u` kept as an
inherited action beside its commit, O2 would still hold, but `L` would keep the atomic path and
the refinement would say nothing about the protocol.

**Requests.** A request written as an entity of the delta, with a key to a row of `H`, is part
of `D`: its existence, its columns and its key are delta variables, and so is the counter of
requests a row of `H` gets from `.retries` (the
[layered-lifecycles design](../design/layered-lifecycles.md#milestone-2-requests-and-bounded-retry)).
A step that creates, moves or answers a request without committing writes only `D`, so it is a
stutter with (iii); the commit writes what `u` writes and, besides, the request and the counter,
which are in `D`, so it meets (ii). Several requests per row and a duplicate after a retry are
more states of `D`, and O2 to O5 hold of them as stated: (C) is still the one obligation, now
read on states where a row has several requests in flight. A duplicate handled as a commit after
the row has moved on is a step of `C` whose guard holds where `u`'s does not, and O4 says that
fails the refinement.

## What transfers and what does not

In the table, `L ⊑` is `L ⊑ʳ_{f,g} H`.

| Check on `H` | Transfers to `L` | Under | Result |
|---|---|---|---|
| state rule `P` (D16) | `P ∘ f` on `Reach(L)` | `L ⊑` | R2 |
| `after(b).assert(ψ)` (D17) | `ψ ∘ f` after each `a` with `g a = some b` that changes the image | `L ⊑` | R3a |
| a step predicate reflexive on states | the same of every step of `L`, stutters included | `L ⊑` | R3 |
| `always(x)` (D19) | `(trig ⇒ x) ∘ f` on `Reach(L)`, per binding | `L ⊑` | R2 |
| `stable(p)`, `unchanged(c…).when(p)` (D19) | the step condition of each, read through `f`, on every step of `L`, stutters included | `L ⊑` | R3 (each holds of a step `x → x`) |
| `precedes(p, q)` (D19) | no trace of `L` through `¬(trig ∧ p) ∘ f` ends in `(trig ∧ q) ∘ f` | `L ⊑` | R4a |
| reachable states, traces | images of `L`'s are `H`'s | `L ⊑` | R1, R4 |
| `□(p ⇒ ◇q)` on every infinite run | on every progressing run of `L` | `L ⊑`, variant | R12 |
| `□(p ⇒ ◇q)` under `WF_vars(Next)` | on every behaviour of `L` that changes state infinitely often | `L ⊑`, variant, no self-loop in `H` | R14 |
| `□(p ⇒ ◇q)` under `WF_vars(Next)` | under `WF_vars(Next)` of `L` | the above, and `L` deadlocks only where `H` does | R15 |
| `□(p ⇒ ◇q)` under `WF_vars(Next)` | on every behaviour of `L` that changes state infinitely often | `L ⊑`, variant on the changing steps, the mapped steps move the image | R14′ |
| `□(p ⇒ ◇q)` under `WF_vars(Next)` | under `WF_vars(Next)` of `L` | the above, and `L` deadlocks only where `H` does | R15′ |
| `□(p ⇒ ◇q)` under `Fair_P` | not without an argument that `f` carries `L`'s fairness to `H`'s | `L ⊑` and that argument | R13 |
| `can_reach(g)` (D22) | **no** | | `RefinementExample.lean::lost_canReach` |
| deadlock freedom | **no** in general; R1 gives it when `H` is deadlock-free and `L` deadlocks only where `H` does (not stated in Lean) | | the `L` of `RefinementExample.lean::lost_canReach`, stuck where its image moves, against that `H` given a step `true → false` (by reading) |

**`can_reach` does not transfer** (`RefinementExample.lean::lost_canReach`). Let `L` have one
state and no steps, and `H` two states `false → true`, `f` constant `false`. `L ⊑_{f,g} H`
holds, every reachable state of `H` can reach `true`, and no state of `L` reaches a state that
maps to `true`. The reason is general: refinement maps `L`'s paths into `H`'s, so it preserves
properties of the form "every path …", never "some path …". The same `L` is stuck at a state whose image `false` moves in `H`; give `H` a step `true → false`
as well and `H` has no deadlock, `L` still refines it, and `L` deadlocks, which is how deadlock
freedom is lost (the theorem states only the `can_reach` half). A `can_reach` of `L` has to be decided on `L`.

**Why `Fair_P` does not transfer.** `Fair_P` (D20) asks, per fair instance, that an instance
enabled from some point on is taken infinitely often. An instance of `H` enabled at `f(s)` need
not correspond to any instance of `L` enabled at `s`, and an instance of `L` taken infinitely
often may map to stutters only. Carrying `Fair_P` needs a relation between the instances of
the two models, which `refines` does not define; R13 states what would have to be shown.

**Self-loops of `H`.** R14 needs that no step of `H` from a reachable state leaves the state
unchanged. Without it, the image of a progressing run of `L` can take infinitely many
self-loops of `H` and still violate `WF_vars(Next)` of `H` (which counts changes of state),
and `H`'s verdict says nothing about it. R12 does not need it, because its hypothesis covers
every infinite run. R14′ asks less: only that the steps of `L` that change its state and map
to a step of `H` change the image, so a self-loop of `H` that `L` never takes, or takes only
by a step that changes nothing, does not matter.

## What an implementation must check

For variable projections (P1), per model pair:

1. **Initial states.** `π(I_L) ⊆ I_H`. With the per-component start sets of D4 (semantics.md), this is a check per
   variable of `H`: its start set in `L` is contained in its start set in `H`.
2. **Mapped actions.** For each use case `a` of `L` mapped to `b`: condition (a) of
   Definition P on `I`.
3. **Stutters.** For each use case of `L` mapped to `stutter`: condition (b), by its write set
   (P2).
4. **The invariant `I`.** Either `I = Reach(L)`, by a BFS of `L` that checks (2) and (3) on
   every explored step (R6a), or a user-given `I` proved inductive, which makes (2) and (3)
   local per action (R6).
5. **The variant**, only for liveness. A measure `v` that every stutter action lowers on `I`
   (P3), or, for R14′ and R15′, every step of a stutter from `I` that changes the state.
   Without a variant, `eventually` and `leads_to` are decided on `L` directly.
6. **For the fair verdicts**: that `H` has no self-loop on its reachable states (R14), or,
   for R14′, that every step of a mapped use case from `I` that changes the state changes
   the image; and, for R15 and R15′, that `L` can move wherever the image of its state can
   move in `H`.

On failure, (2) or (3) has a step `s →a t` from a state of `I`. When `s ∈ Reach(L)`, as on a
search, R4 gives the trace of `H` it should have been: the image of a trace of `L` to `s`,
followed by `π(s) →b π(t)` or by nothing. A state of a given `I` outside `Reach(L)` has no
trace of `L` to it.

## The implementation

`rdra-ish refines L` (claim N19 of [claims.md](./claims.md)) checks items 1 to 4 above for the
pair a `refines(...)` block of `L` names
([language reference](../language-reference.md#refinement-between-two-models-refines)):

```rdra
refines("refines_order.rdra")
  .maps(Order, Order)
  .maps(Order.status, Order.status)
  .maps(Order.paid, Order.paid)
  .maps(RecvPlaceAck, Place)
  .maps(Pay, Pay)
  .stutter(SendPlace)
  ...
```

**The projection.** `L` and `H` are built at the same bounds, each entity of `H` at the slots
of the entity of `L` it maps from (`core/refines.rs::Pair::build`). Every variable of `H`'s
built system reads one variable of `L`'s, slot for slot, with the same domain and base value:
an entity's existence its entity's existence, a column the column `.maps` names, a key the key
between the two entities `L`'s rows are read from, with the same role. That is Definition P's
`ι` and `π(s) = s ∘ ι` (`Pair::project`); `L`'s other variables are dropped. A column of `H`
with no variable (one nothing reads or writes) holds its base value in every state of `H`,
and needs no map. A variable of `H` nothing maps, two columns of different domains, a use case
of `L` with a step and no map, and a name `H` does not have are errors before any state is
explored, and so are the constructs the projection does not cover: a `drives` proposition,
a split use case or an event in `H`, a read of `now` in either model, a mapped entity of `L`
outside its lifecycle (one published to other models), a split use case of `L` mapped to a
step, a step mapped to a use case of `H` that writes no state, and a `.variant` or `.invariant`
condition that reads no entity of `L`'s lifecycle.

**The check.** (R-init) is checked on every initial state of `L` against `H`'s initial
states. A search of `L` at the caps of `--max-states` and `--memory` then reads every move from
every reached state, self-loops included, which is the check of Theorem R6 with
`I = Reach(L)` (R6a): a move by an action of a use case mapped to `b` must have, among the
moves `H`'s own successor function gives from `π(s)`, one by an action of `b` that reaches
`π(t)`; a move of a stutter must have `π(t) = π(s)`. A search that stops at a cap decides
nothing by itself: with no invariant that establishes the refinement (below) it is the error
`RefinesUndecided`.

**Lemma P2 in the code.** A stutter whose write set (`action_writes`) holds no variable `π`
reads meets condition (b) on every state, and its moves are not compared; the summary names
these use cases and counts their steps. The write set is P2's frame: the successor is held to
it as it writes (claims A1 and B6). In the sample, sending each request writes only the
request column, which `π` drops, so both sends are discharged.

**A failure (R4).** For the first failing move of each action of `L`, `refines` prints the
trace of `L` from an initial state to the move's source and the move, the image of that trace
in `H` (its mapped use cases with the stutters removed, the trace of Theorem R4) and the state
it reaches, what the move does to the image, and what the use case of `H` does from there, or
that it is not enabled there.

**The transfer (R2, R3a).** After a passing check, `refines` decides `H`'s own checks and
reports which of them hold of `L` (`core/refines.rs::Pair::transfer`; `--no-transfer` skips
it). A search of `H` at the bounds it was built at, the bounds above with each entity at the
slots of the entity of `L` it maps from, under the same caps, evaluates every state rule and
`after` assertion of `H`, as `verify` does on their cones (a cone's verdict is the whole
model's: Theorems A1 and A2 of [cones.md](./cones.md)). Then, per check:

- a state rule `P` (D16) that holds on `Reach(H)` is printed
  `transferred: <name>: holds on every reachable state of this model, read through the mapping (R2)`:
  `P ∘ π` holds on `Reach(L)`, `L ⊨ π⁻¹(P)`. This is a statement about `L`'s rows read as
  `H`'s, not a rule of `L`; a rule `L` states itself is decided by `verify` on `L`.
- an `after(b).assert(ψ)` (D17) that holds on `H` is printed `transferred: <name>: after b:
  holds, read through the mapping, after every step of <the use cases of L mapped to b> that
  changes the image (R3a)`. A step of `L` mapped to `b` that leaves the image unchanged is
  not covered, as D17 does not cover such a step of `H`. When no use case of `L` maps to `b`,
  the line reads `transferred: <name>: after b: no use case of this model maps to b, so it says
  nothing here (R3a)`.
- a check `H` breaks is printed `not transferred: <name>: the refined model breaks it`, with
  `H`'s counterexample on stderr. Nothing follows for `L`: R4 maps traces of `L` into `H`, not
  back, so `L` may or may not break `P ∘ π`.
- an `always`, `stable`, `unchanged` or `precedes` property of `H` that `H`'s search finds
  holding, decided on its graph as `verify` decides it on a cone's
  (`ComponentRun::decide_property`), is printed `transferred` with the result that carries it:
  `always(x)` `holds on every reachable state of this model, read through the mapping (R2)`,
  per binding `trig ⇒ x` read through `π`; `stable` and `unchanged` `holds of every step of this
  model, a stutter included, read through the mapping (R3)`, since a step whose image does not
  change meets both (D19 reads `s' = s` as no break); `precedes(p, q)` `holds of every finite
  trace of this model, read through the mapping (R4a)`. One `H` breaks is printed `not
  transferred` with `H`'s counterexample, as a broken rule is.
- `H`'s `eventually` and `leads_to` properties transfer under a variant, as the next part
  says. Its `can_reach` goals are printed `not transferred`: `can_reach` never transfers
  (`RefinementExample.lean::lost_canReach`), and is decided on `L` by `verify`.

A search of `H` that stops at a cap transfers nothing (a check it found broken is printed as
broken, the others `not transferred` as undecided on the refined model; an `eventually` or
`leads_to`, broken or not, is `not transferred` for a reason of its own where one comes
first: no variant, a stopped search of `L`, a variant a step does not lower, or a mapped
step that leaves the image unchanged), and a failed
refinement transfers nothing, nor does an overlay that does not run (`RefinesNeverRuns`,
`RefinesStuck`): `transfer: none`. The transfer does not change the exit status, which the errors of the
`refines` block decide (the refinement, its invariant, its variant, an overlay that does not
run, a search that stopped with no invariant to decide): a check `H` breaks is `H`'s
finding, for `verify` on `H`.

*Bounds.* Both verdicts are bounded: the refinement holds at the bounds the `bounds:` line
names, and `H`'s verdict is taken at the bounds `H` was built at for it. So a transferred
check holds of `L` at those bounds. `verify` may prove a rule of `H` for any number of rows
with z3; that adds nothing to a refinement by the search, because R2 needs `L ⊑ʳ H` at the same
bounds (Corollary R2∞), and the search is at fixed bounds. A refinement by an invariant,
proved with z3 for any number of rows, gives it at every slot count (below).

*In `verify`.* `refines` reports the transfer; `verify` on `L` uses it only for the checks of
`L` that are checks of `H` read through `π`, as the next part says.

**Checks `verify` leaves to the refinement.** `verify` on `L` does not explore a check of `L`
that is, as built, a check of `H` read through the mapping, when the refinement holds at
`verify`'s own bounds and `H`'s own search finds the check holding there
(`core/refined.rs`, `cli/src/verify/refined.rs`). `--no-refines-skip` turns this off, and the
run is then the run of a model without the block, its output byte for byte.

- *The equivalence (`Pair::same_checks`).* A check of `L` is *the same* as a check of `H` when
  it equals, as `verify` builds it, `H`'s check as `H` is built, with each variable `v` of `H`
  replaced by `ι(v)`, the variable of `L` that `π` reads it from (a column by the column
  `.maps` names, never by its name), and each entity of `H` by the entity of `L` its rows are
  read from. It is compared only after the system `verify` built of `L` is found to have the
  variables and entities of the one the mapping was built on, and every entity of `H` the
  slots of its entity of `L` and that entity's existence. Then, at every state `s` of `L`, the
  check of `L` reads at each slot what the check of `H` reads at that slot of `π(s)`: the same
  values, of the same domains (`Pair::build` requires them), over binders that range over the
  same slots, present in `s` exactly where they are present in `π(s)`. So the check of `L` holds
  at `s` exactly when the check of `H` holds at `π(s)`. Two forms are compared, each in full:
  a state rule over the present rows of one entity (`forbidden`, `invariant`, `required`,
  `exclusive`: the same kind, binders, body and premises), and a temporal property with no
  `.fair(...)` on either side (the same binders, link, form, operands and `unchanged` columns).
  Nothing else is the same as anything: an `after` assertion reads the rows its step binds,
  and the refinement matches a step of `L` with a step of `H` by its image, not by those rows
  (and R3a says nothing of a step of `L` that leaves the image unchanged, where D17 checks
  `L`'s); a rule the keys add, a rule over two entities, a quantifier and a `@check` are not
  compared yet; and a `can_reach` does not transfer.
- *When the refinement decides it.* The run is a whole one (no `--entity`, `--buc`, `--without-usecase`, `--without-buc` or `--actor`), the
  block's mapping builds at `verify`'s bounds, with `H` built at the bounds `refines` builds it
  at for them (each entity at the slots of the entity of `L` it is read from), and the
  refinement holds at those bounds: by the search of `L` (R6a), which `verify` runs as `refines`
  does, under `verify`'s state cap and memory limit; or, when the search does not show it and
  finds no failing step, by the block's `.invariant(...)` (R6), with the z3 of `verify`'s proof
  for any number of rows, or without z3 on the invariant's states at these bounds. `H`'s own
  search at those bounds (`Pair::transfer`) must then find `H`'s check holding: a state rule
  and `always` transfer by R2, `stable` and `unchanged` by R3, `precedes` by R4a. An
  `eventually` or `leads_to` is left to the refinement only when it transfers in the form
  R15′, under `L`'s `WF_vars(Next)`, which is how `verify` reads a property of `L` without a
  `.fair(...)`; the form R14′ says less (only of the behaviours that never stop), and such a
  property is checked on `L`.
- *Soundness, in Lean.* `Deep/RefinesSkip.lean` renames a rule body and a property of `H` by
  the projection (`Proj.renBody`, `Proj.renProp`), and proves that a renamed check reads at a
  state what the check reads at its image (`ruleHolds_ren`; `trig_ren`, `ev_ren`, `goal_ren`,
  `liveTrig_ren`, `liveGoal_ren`, `stepOk_ren`, `both_ren`), from the fact that a row of
  `π(s)` agrees with the row it is read from on every column and key the projection reads
  (`Proj.row_agree`). Composed with the transfer theorems, `skip_rule` and `skip_prop` say
  that with a passing check of the refinement, `H`'s verdict, and `L`'s check the renamed one,
  `L`'s check holds of `L`: a rule on every reachable state, a property at every binding in
  the form `verify` decides it.
- *What `verify` prints.* The plan says what the block decided:
  `refines: <H>: the refinement is established by the search (R6a) at these bounds; <n> of the
  <m> checks of this model that are its checks read through the mapping hold there, ...`, or,
  when it decides nothing, `refines: <H>: <why>, so each check of this model is checked here`.
  Each check it decides is printed, before `result:`, as
  `transferred: <name>: ok (by refinement: <check of H> on <H>, R2)` (or `R3`, `R4a`, `R15′`).
- *TLC and the engine comparison.* A check left to the refinement leaves the run before its
  cones and property runs are built: no BFS cone, property run, TLA+ module or TLC run reads
  it, so `--with-tlc` has nothing of it to compare, and the comparison of the two engines on
  the other checks is unchanged. Its verdict comes from neither engine, but from the
  refinement and `H`'s search; it is held instead to `L`'s own search by a differential (claim
  N19), and `--no-refines-skip` checks it on `L` with both engines. The proof still reads a
  state rule left to the refinement: the refinement at `verify`'s bounds says nothing of other
  numbers of rows. A check left to the refinement is not read for vacuity (D18): that some
  reachable state meets a premise is a "some path" property, which a refinement does not carry.
- *Models without the block.* `verify` reads the block only when there is one, so a model
  without it is explored whole.

In the sample, the protocol model states `H`'s rule
`forbidden(Order, Order.status == draft, Order.paid == true)` and its
`leads_to(Order.status == placed, Order.status == confirmed)` itself. `verify` on it leaves both
to the refinement (`// expect verify: ok; transferred: Forbidden_Order_0 PlacedConfirmed`), and
`verify --no-refines-skip` explores them, `ok` too. The fixture `swap.rdra` maps its two Bool
columns crosswise: it states `H`'s rule on the column that is `H`'s `paid` through the mapping,
which `verify` leaves to the refinement, and the same text on its own `paid`, which is another
rule of `L`, which `L` breaks, and which `verify` checks and fails on.

**The variant (item 5).** The block may declare one variant, a list of conditions on the rows
of `L`'s entities:

```rdra
refines("refines_order.rdra")
  ...
  .stutter(SendPlace, SendConfirm)
  .variant(Order.request == idle)
```

Its value at a state is the number of present rows of each condition's entity that meet the
condition, summed over the conditions (`core/refines.rs::Pair::variant_value`). Each
condition is one comparison of a column of one entity, the form of a predicate's argument,
read on a row as a property's operand is (the build reads it as the operand of a property
`always(cond)` of a copy of `L`, `refines.rs::with_conditions`, and takes it back out of the
built system, `refines.rs::conditioned`). A count is a natural number, so
the variant never goes below zero: Definition V's `v : S_L → ℕ` holds by construction, and a
variant that could go negative cannot be written. This is the smallest form P3 licenses that
the language's predicate arguments express. Not chosen: a conjunction of comparisons per term,
which predicate arguments do not parse; an Int column summed, which would need the domain's
lower bound in the argument; a lexicographic tuple, which Definition V does not cover (a
bounded tuple can be encoded in ℕ, but the variant would then have to be written as that
encoding); and a variant per stutter use case, which no theorem licenses, since one measure
has to fall on the stutters of every use case together.

On the search of `L` that checks the refinement, `refines` checks, on every step of `L` from a
reached state that changes the state:

- a step of a stutter, discharged by P2 or not, lowers the variant (`VariantCh` of
  Definition V′, Lemma P3 with `I = Reach(L)`). One that does not is the error
  `RefinesVariant`, with the trace of `L` to the step and the variant's value before and
  after it, at most one per action of `L`;
- a step of a mapped use case changes the image (`ImageMoves`). The first one that does not is
  printed as a note with its trace. It is no error, since the refinement holds, but no
  liveness property transfers;
- for R15′: a reached state of `L` with no step to another state has none in `H` from its
  image either, by `H`'s successor function from `π(s)`. The first one that does is printed
  with the use cases of `H` that move there and the trace of `L` to it. An overlay is read
  for it on a complete search only; a `refines(...)` block with a variant is read on any
  search, so on one that stopped at a cap the note can name a state the search did not
  expand, which may have a step. No liveness property transfers from a stopped search.

**A variant an overlay derives.** An `overlays(...)` block with no `.variant(...)` and a
`.retries(n)` on an `.implements(u)` gets the variant the elaboration derives
(`core-root/layer.rs::Retry`), written as conditions of the form above, so it is checked as a written one
is, on every changing stutter step of the search. Its value is
`v(s) = Σ_{retries} w · Σ_{e} left(e) + Σ_{r} weight(r)`, where `e` ranges over the present rows
of the entity `E` a request entity `R` is keyed to, `left(e)` is the tries the counter of `e` has
left, `r` ranges over the present rows of every entity, `weight(r)` is the sum over the `Enum`
columns the layer adds of `rank(r.c)`, `rank(x)` is the length of the longest path from the value
`x` along the arms that the stutters of the block's `.implements` write on that column, and `w`
is one more than the weight of a new row of `R`. Each count of `left(e) ≥ k` and of `rank(r.c) ≥ j` is one condition, and `w` copies
of a condition count it `w` times, so `v` is a sum of counts and a natural number.

Why the check then passes, when it does: a send creates a row of `R`, which adds `w - 1`, and
moves the counter of its row up one, which takes `w` off, so `v` falls by one; any other stutter
that moves one row along an arm `x → y` of a graph with no cycle has
`rank(y) < rank(x)`, since a longest path from `x` can start with that arm. This is an argument
about when the derived `v` is a variant, not a premise of the transfer: R14′ and R15′ need a
variant, and the search decides that this one is. A stutter that writes neither the request nor
the counter, a retry that moves a row of `R` back along a cycle (the elaboration ranks a cycle
as if its closing arm were not there), or a send that is not counted fails it with
`RefinesVariant` and its trace, and nothing of `H`'s liveness transfers.

The bound caps the requests sent. A stutter that loses a request for good is a stutter like
another and lowers `v`. Once every try of a row is lost, that row stays where `H` can still
commit `u`; a state where nothing else can move then fails the deadlock condition of R15′
(`RefinesStuck`), and the variant has no part in it.

**The liveness transfer (R14′, R15′).** `H`'s search for the transfer decides each of its
`eventually` and `leads_to` properties under `WF_vars(Next)` alone
(`ComponentRun::decide_liveness` with `Fairness::WfNext` on a copy of `H` with every `.fair`
dropped, so `Fair_P = true` by D20). A property `H` holds there is printed

- `transferred: <name>: holds of this model under WF_vars(Next), read through the mapping (R15′)`
  when the refinement, the variant, the mapped steps and the deadlock condition hold: by R15′
  per binding of D21, with `p` the trigger and cause of the binding and `q` its goal, every
  behaviour of `L` under `L`'s `WF_vars(Next)` meets the property read through `π`;
- `transferred: <name>: holds, read through the mapping, on every behaviour of this model that never stops; ... (R14′)`
  when all but the deadlock condition hold: by R14′, on every behaviour of `L` that changes
  state infinitely often. A behaviour that stops where `H` can move may break it.

A property of `H` with a `.fair(...)` that holds without it transfers the same way, the claim
being under `WF_vars(Next)` alone, which implies it under any fairness `L` adds. One that `H`
breaks without its `.fair` is not transferred: its verdict holds under `Fair_P`, and carrying
`Fair_P` needs a correspondence between the instances of the two models (R13), which `refines`
does not have. The others are `not transferred` with the reason: no variant, a search of `L` that stopped
(the variant and the side conditions were read on part of it), a variant that
fails, a mapped step that leaves the image unchanged, a property `H` breaks under `WF_vars(Next)` (its
counterexample in `H` on stderr), or a search of `H` that stopped. A variant that fails makes
`refines` exit 1, after the transfer of the rules, which the variant does not affect.

*Fairness and bounds.* The claim is always under `WF_vars(Next)` of `L` (or on its behaviours
that never stop), never under a `.fair` of `L`: `L`'s own properties are `L`'s, and `refines`
transfers `H`'s. The bounds are those of the transfer of the rules: the refinement and the side
conditions at the bounds the `bounds:` line names, `H`'s verdict at the bounds it was built at
for it; so a transferred property holds of `L` at those bounds.

In the sample, `H`'s `forbidden(Order, Order.status == draft, Order.paid == true)` transfers:
no reachable state of the protocol model has a draft order that is paid (the protocol model
states the same rule itself, which `verify` leaves to the refinement, above); and `after(Confirm).assert(Order.status == confirmed)` transfers
to the steps of `RecvConfirmOk`. So do `H`'s `stable(Order.paid == true)`, on every step of
the protocol model, the sends included, and
`precedes(Order.paid == true, Order.status == confirmed)`, on its every trace. With the
variant `Order.request == idle`, the orders with no request out, which each send lowers
from 1 to 0, `H`'s `leads_to(Order.status == placed, Order.status == confirmed)` and
`eventually(Order.status == confirmed)` transfer under the protocol model's `WF_vars(Next)`:
every placed order of the protocol model is confirmed in the end. The protocol model states the
`leads_to` itself and not the `eventually`, which `verify` on it would need written there to
decide.

**The invariant (item 4 in its local form, R6).** The block may declare an invariant of `L`:

```rdra
refines("refines_order.rdra")
  ...
  .invariant(Order.paid == true)
  .when(Order.request == waiting, Order.status == placed)
```

Each `.invariant(r, ...)`, with the `.when(g, ...)` that may follow it, is one condition: every
present row of the entity they read that meets every `g` meets every `r`, the reading of the
rule `invariant(E).when(g...).then(r...)` (D16). `I` is the set of states of `L` that meet every
condition. This is the smallest form that states the invariants the projection instance needs,
an implication between the columns of a row, in operands the language already has: a chain
method takes comparisons only, not `or` or `not`, and a `.when` after an `.invariant` is the
rule's own `.when ... .then`. A condition is built as the property `always(not (g...) or
(r...))` over its entity (`refines.rs::with_conditions`), read as the variant's conditions
are, and then held as a rule of `L` (`refines.rs::conditioned`). Not chosen: a condition
across two entities (`.along`), which the property form reads but a one-binder rule of the
prover does not; a list of `forbidden` combinations, which states the same per row but reads
backwards; a `.variant`-style list of single comparisons, which cannot state an implication.

`refines` then checks the refinement by R6 with `I`, action by action, with no search
(`prove/refine.rs::prove_refinement`), over the encoding `prove` uses (z3.md), whose states
hold any number of rows:

1. *`I` is inductive*: `prove` proves the conditions as rules of `L`, with the helper lemmas
   every model gets (an absent row holds base values, a row of an entity nothing deletes is
   never deleted, a key never names a parent that does not exist yet) and no mined lemma or
   lemma from a counterexample to induction, so that `I` is the user's. The kept set `K` (the
   conditions and the kept helper lemmas) is inductive and holds the initial states, and
   `K ⊆ I`; R6 is applied with `K`. A condition that is not inductive is
   `RefinesInvariant` with the step that breaks it, one an initial state breaks
   `RefinesInvariantInit`.
2. *(R-init)*: `Decl_L ∧ Init_L ∧ ¬Init_H∘π` is unsatisfiable, where `Init_H∘π` is `H`'s
   initial facts with each function of `H` read as the function of `L` its variable is read
   from, and each sort of `H` as the sort of the entity it is read from (`prove/refine.rs::lift`,
   by `prove/smt.rs::Expr::rewrite`).
3. *Definition P (a)*, per action `a` of `L` mapped to `b`:
   `Decl_L ∧ K ∧ Step_L(a) ∧ ⋀_{b', σ} ¬Match(b', σ)` is unsatisfiable, over the actions `b'` of
   `b` and the bindings `σ` of their params to the params of `a` of the entity they map from.
   `Match(b', σ)` is `H`'s step of `b'` lifted: its guards on the image of the pre-state, and its
   successor functions equal, on every row, to those of `a` on the variables `π` reads. A fresh
   choice of `b'` is taken to be the value `a`'s successor holds in its cell, the one value any
   match can choose. A param of `b'` with no param of `a` of its entity is left to an `exists`.
   A failure is `RefinesLocalStep` with the solver's model decoded to rows, as `prove` prints a
   counterexample to induction.
4. *Definition P (b)*, per stutter whose write set holds a variable `π` reads (Lemma P2
   discharges the others): `Decl_L ∧ K ∧ Step_L(a) ∧ π(t) ≠ π(s)` is unsatisfiable;
   `RefinesLocalStutter` otherwise.

Every query is sound for the encoding's states, which include every state of `L` at every slot
count (z3.md, Proposition 2), so `unsat` for all of them is P1's hypothesis at every slot count,
at the run's Int range: `L ⊑ʳ_{π,g} H` there (Theorem P1, R6). The binding of params and the
choice of fresh values are a sufficient form of the match, never a wider one: a step of `H` they
miss fails the query, it does not pass it. A step of `H` with a guard or an effect the encoding
cannot express is refused (out of scope), since its lifted match would admit more than `H`
does. The one guard the encoding leaves out without refusing is the room of an addition
(`sets(UC, E.col == E.col + k)`: `col ≤ m − k`, `Guard::reads_bound`), which reads the top `m`
of the Int range. The lifted match of the addition asks `π(t)` to hold `col + k`, and a state
of `L` at the run's Int range holds no value above `m`, so on the steps of `L` at that range
the match holds only where the room does: the match admits no step `H` lacks there.

*Translation validation.* The lifting stands between two encodings, so its output is held
to the native semantics (`prove/refine.rs::validate`). On the moves of a search of `L` at the run's
bounds, up to 20,000 of them (`MOVE_CAP`; 1,000,000, `DEEP_MOVE_CAP`, in a test build of `rdra-ish-core` or under
`RDRA_ISH_CHECK_LEMMAS=1`, which CI's `formal-verify` sets; the output says `(capped)` past it), and on every move
from every state of `L` at those bounds (reached or not, absent rows at base) where `K` holds,
when `L` has at most 200,000 such states with or without `K` (`refines.rs::UNIVERSE_TV`; the
output says when they are too many to read), read by the encoding's ground evaluator: where the lifted match of a
mapped action holds, `H`'s own successor function must have the step from `π(s)` to `π(t)`;
the lifted "image unchanged" of a stutter must agree with `π(t) = π(s)`; where `H`'s lifted
initial facts hold on an initial state of `L`, its image must be initial in `H`. `H`'s own
encoding is held to its native steps and comparisons as `prove` holds `L`'s (`step_faults`,
`compare_faults`), and `K` to explored states by `prove`'s `certify`. A disagreement is a
`fault:` line, and the refinement is not claimed. `refines` still searches `L`: where the
invariant establishes the refinement and the search is complete, the search must agree, or it
is a fault; where the invariant does not, the search's verdict (R6a) carries the transfer at
the bounds, and `refines` exits 1 for the invariant's error. A search that stops at a cap does
not undo a refinement the invariant established; the liveness side conditions, read on the
search, then transfer nothing.

*Without z3*, or with `--bounded`, the same conditions are checked at the bounds on every
state of `L` that meets `I` and whose absent rows hold base values, enumerated without a search
(`refines.rs::Pair::check_bounded`; deleted rows keep base columns and any key): that is R6
with that set at those bounds, and the output says so. When `L` has more than two million
states with absent rows at base, meeting `I` or not (`cli/src/refines_cmd.rs::BOUNDED_CAP`), it decides nothing
(`RefinesUndecided`).

The output names how the refinement was established: `refinement: established by the
invariant (R6), with z3, for any number of rows at Int 0..m`, `... on its states at these
bounds, without a search and without z3`, or `... by the search (R6a) at these bounds`.

*For any number of rows.* With the refinement by the invariant and z3, `refines` also asks
`prove` for `H`'s state rules, and a rule it proves (for any number of rows) is printed
`transferred: <name>: holds on every reachable state of this model, read through the mapping,
for any number of rows at Int 0..m (R2 with the refinement by the invariant and the refined
model's proof of it)`. By Corollary R2∞ over the slot counts at the run's Int range: the
refinement holds at each (the queries above), and the rule of `H` at each (z3.md, Theorem 1,
whose scope holds every slot count at which the model builds). The other transfers stay at the bounds of `H`'s search.

In the sample, `RecvConfirmOk` reads no `paid` and maps to `Confirm`, which needs a paid order,
so its step maps only on states where a waiting, placed order is paid: the invariant above.
z3 proves it inductive and every query unsatisfiable, so the refinement holds for any number of
rows, and `H`'s `forbidden(Order, Order.status == draft, Order.paid == true)`, which z3 proves on
`H`, holds of every reachable state of the protocol model for any number of orders. The fixture
`inv_weak.rdra` declares instead that a waiting order is not confirmed: inductive, but it keeps
the waiting, placed, unpaid order no search reaches, from which `RecvConfirmOk` confirms where
`Confirm` cannot; R6 fails there with that state, and the search (R6a) passes.

**The Lean checker.** `proofs/lean/RdraIsh/Deep/Refines.lean` writes the same check over two
models of the deep embedding: `Refines.Proj` is the projection, and `Refines.check` asks
(R-init), that a list `I` of states holds the initial states of `L` and is closed under
`Model.succ`, and (R-step) on `I`, every step of `H` asked of `Model.succ`.
`Refines.check_sound` proves that a passing check gives `L ⊑ʳ_{π,g} H` between the two
models' `namedLts`, by Theorem R6 with the invariant `I`, and `Refines.check_holds` and
`Refines.check_trace` carry R2 and R4 to it. For the transfer, `Refines.check_rule` proves
that with a passing check, a state rule `r` of `H` (`Model.ruleHolds`) that holds on a list
`J` of states of `H` closed under `Model.succ` and holding its initial states
(`Refines.closed`, so `Reach(H) ⊆ J` by `Refines.reach_mem_of_closed`) holds, read through
`π`, on every reachable state of `namedLts L`; and `Refines.check_after` that an `after`
assertion of `H` that holds after every step from `J` (`Refines.afterOn`, the reading of
`Model.afterBroken`) holds after every step of `H` of its use case from `π(s)` to `π(t)`, for
every step `s →a t` of `L` from a reachable state mapped to some `b` that changes the image,
and that a step of `H` by `b` goes from `π(s)` to `π(t)`. `scripts/check-lean-refines.sh`, in CI's
`formal-verify` job, dumps 721 pairs (`dump_refinement_pairs`; `refines-check` prints this count and the dump's
other counts below in its summary line, `proofs/lean/RefinesCheckMain.lean`, and no test
asserts them): the pairs of
`crates/rdra-ish-cli/tests/fixtures/refines`, the sample, and pairs drawn from the random
models of the reference harness, each extended by a column and a stutter that moves it, with
a mapped arm or `sets` changed to write another value, or the stutter made to write a mapped
column, in some. `lake exe refines-check` explores each low-level model by `Model.explore`,
and its verdict, its (R-init) and the use cases with a failing step must be those of
`refines`, whose own search and successor functions are the Rust code's. The discharge by P2
is held to it too: Lean compares every stutter step. Planted in the Rust check by hand, a P2 that
discharged every stutter, and accepting any step of `H` for a mapped one, each made lines of
the dump differ.

The transfer is held to it the same way. Each line also carries the checks of `H` that Rust's
search of `H` finds holding and broken, and those `refines` reports transferred; Lean
explores `H` by `Model.explore`, decides each check by `Refines.ruleOn` and `Refines.afterOn`,
and requires both lists and the transferred ones (all that hold when the pair refines, none
otherwise) to be Rust's. As a check of `check_rule` and `check_after` on data, it also reads
each transferred check directly on the explored states of `L`. On the dump's 721
pairs, 1,486 checks transfer and 973 are broken on `H`, and no line differs. Four faults
planted in the dump's lines (a transfer of a rule `H` breaks, planted in the transferred list, which both the comparison of the lists and the
direct reading reject; a transfer for a pair that does not refine; a dropped transfer; a check of `H`
reported broken that holds) are each reported. Planted in the Rust code by hand, a transfer that
ignored the refinement's verdict made lines of the dump differ, and a search of `H` blind to broken
`after` assertions made the 2 lines of the fixture `transfer.rdra` differ, in the `H` verdict,
the transfer and the direct reading.

The liveness transfer is held to it on the side conditions and on the transfer's logic.
`Refines.variantOk`, `Refines.imageMovesOk` and `Refines.deadlockOk` are the three checks above
on a list `I` of states of `L` and a measure (`Refines.Measure`, per condition an entity and a
row predicate of the deep model; `Measure.value` counts the present rows that meet it).
`Refines.variant_sound`, `Refines.imageMoves_sound` and `Refines.deadlock_sound` prove that,
with a passing `check`, they give `VariantCh`, `ImageMoves` and R15's deadlock condition
between the two models' `namedLts`, and `Refines.check_leadsTo` and
`Refines.check_leadsTo_changing` carry a verdict `H ⊨_{WF} □(p ⇒ ◇q)`, for any two state
predicates, to `L` by R15′ and R14′. The dump writes each pair's variant in the deep model's
indices, translated from the condition as the model reads it apart from the build, Rust's three
side conditions, the liveness properties of `H` its search finds holding and broken under
`WF_vars(Next)`, and those `refines` transfers in each form; the drawn pairs get the variant
`A.rf == r0`, which `RfStep` lowers, or in some `A.rf == r1`, which it raises, and the fixtures
`live.rdra`, `variant_rises.rdra`, `variant_still.rdra` and `variant_stuck.rdra` a variant
that holds, one that fails, a mapped step that leaves the image, and a model that stops where
`H` moves. `lake exe refines-check` recomputes the three conditions on its own search and
requires them to be Rust's.

`H`'s verdicts are Lean's own. The deep model carries `H`'s temporal properties
(`Model.props`, read from the properties as the model states them, apart from the build), and
`Deep/Temporal.lean` gives them D19 to D22's meaning, with the binding and trigger defined before D19, over any transition system of deep states:
per binding, the trigger `trig_b` (every bound row present, every owner equality of the
`.along` link), the operands read on the bound rows, and per form the condition of D19, D21
under `WF_vars(Next)` (`LTS.LiveHolds` with D21's `trig_b ∧ cause_b` and `goal_b`, `.present()`
included) or D22 (`Property.HoldsAt`). `Property.decide` decides each form on an explored graph
of the system, numbered by index (`GraphCheck.lean`): `always` on every state, `stable` and
`unchanged` on every edge, `precedes` by a set of states closed under the steps outside
`trig ∧ p` that meets no state of `trig ∧ q`, `can_reach` by a backward least fixpoint, and
`eventually` and `leads_to` by the greatest fixpoint of the states outside the goal that cannot
move or can move to another such state: the states from which a behaviour that satisfies
`WF_vars(Next)` can avoid the goal forever, by staying where no step leaves or by changing
state forever. `Property.decide_sound` proves that on a graph that is the system's
(`Graph.ok`: its initial states and each state's successors, in order, are the system's, which
is checked, not assumed), a property `decide` finds holding holds of the system at every
binding. The liveness proof needs no claim that the iteration reached its fixpoint: a fair
behaviour that violates the property at `i` visits from `i` on a set of states outside the goal
in which every state that can move has a successor of another state in the set (else the
behaviour would stand still where a step leaves, against `WF_vars(Next)`), and every iterate
keeps such a set. `Refines.check_prop_leadsTo` and `Refines.check_prop_leadsTo_changing` then
carry an `eventually` or `leads_to` that Lean decides on a graph of `namedLts H` to `L`, at
every binding, with the predicates `p` and `q` of R15′ and R14′ being D21's trigger, cause and
goal as `Property.liveTrig` and `Property.liveGoal` read them from the property: neither the
verdict of `H` nor the reading of the bindings is a hypothesis.
`lake exe refines-check` decides each liveness property of `H` itself, requires the ones that
hold and those broken to be Rust's (`decide_liveness`), and the transferred ones to be exactly
what the two theorems license of Lean's verdicts; it also decides each transferred under
`WF_vars(Next)` directly on `L`'s own graph, with the trigger and goal read through `π`
(`Graph.live`, whose soundness gives the property of `L`).

The safety forms transfer the same way, with the refinement alone. `Refines.check_always`
(R2), `Refines.check_stepProp` (R3: a step whose image does not change meets the step condition
of `stable` and `unchanged`, `Property.stepOk_refl`) and `Refines.check_precedes` (R4a) carry an
`always`, `stable`, `unchanged` or `precedes` that Lean decides on `H` to `L`, read through `π`.
The dump writes the ones `H`'s search finds holding and broken (`ComponentRun::decide_property`)
and those `refines` transfers; `refines-check` decides each itself, requires the three lists to
be Lean's (all that hold transfer when the pair refines, none otherwise), and decides each
transferred one directly on the image of `L`'s graph. A pair whose `H` has a property outside
the deep fragment (a comparison of two entities' columns, or a column no variable holds) is left out of the dump, as is a pair whose `L` has more than 400 states (`MOST_PAIR_STATES`), whose search of `L` or of `H` stops, or whose mapping is refused. The drawn
pairs include those of `gen::prop_model`, keyed models with one to four properties of random
forms, `.present()` and `.along(B, A)` at times. Of the dump's 721 pairs 705
have a variant, 68 fail it, 1 has a mapped step that leaves the image, 41 stop where `H` moves;
Lean decides 166 liveness properties of `H`, 79 transfer, and 162 `always`, `stable`,
`unchanged` or `precedes` properties transfer; no line differs. Faults planted in the lines
are each reported: Rust accepting a variant a step does not lower; a variant Rust reads
otherwise than Lean; a missed mapped step that leaves the image; a missed stop; a liveness
transfer after a failed variant; a transfer under `WF_vars(Next)` of one licensed only for the
behaviours that never stop; a liveness property of `H` reported broken that holds; a safety
property reported broken that holds, one `H` breaks transferred, and one dropped from the
transfer; and `.present()` read on every goal the other way round, with Rust's verdicts kept.
Planted in the Rust code by hand, a variant check that skipped the stutters P2 discharges made 50
lines differ, a deadlock check that counted `H`'s self-loops as moves 204, and a transfer that
ignored a failed variant 1 (on the dump of 2026-12-02), and a transfer of the safety
properties that ignored the refinement's verdict 43 (on the dump of 2026-12-03); each count is
of the lines `refines-check` reported as differing on that dump.

The invariant is held to Lean the same way. `Refines.checkInv` is Theorem R6 on two deep models
with a Boolean invariant of `L` (`Refines.Inv`, per condition an entity and a row predicate)
read on a list `U` of states: (R-init); every initial state meets it and is in `U`; from every
state of `U` that meets it, every step reaches a state of `U` that meets it and meets (R-step).
`Refines.checkInv_sound` proves a passing check `RefinesReach` between the two models'
`namedLts` (via `refinesReach_of_inv` with `· ∈ U ∧ inv ·`), `Refines.checkInv_reach` that
every reachable state of `L` meets the invariant, and `Refines.checkInv_rule` R2 through it. The
dump gives each line with an invariant its conditions in the deep model's indices, Rust's
bounded check (`check_bounded`: its verdict, (R-init), whether an initial state is outside the
invariant, the use cases with a step that leaves it and those with a step that fails), and, on
the fixtures, the sample and some drawn pairs, z3's verdict (`prove_local`: the invariant
proved inductive, the refinement established). The fixtures `inv_ok`, `inv_init`, `inv_open`,
`inv_weak` and `inv_guard` declare an invariant that establishes the refinement, one that
misses an initial state, one not inductive, one inductive but too weak (R6 fails, R6a passes:
the expected incompleteness), and one where both fail; the drawn pairs get a condition every
state meets, or `A.rf == r0`, which `RfStep` breaks, in some. `refines-check` enumerates every
state of `L` at the bounds whose absent rows hold base values (`Refines.wfStates`, the states
`check_bounded` ranges over; a column the lifecycle never reads keeps its base, as it has no
variable in Rust), up to 3,000 and for an `L` without split use cases, reads each part on them, requires each to be Rust's and a
passing one to pass `checkInv`; where z3 proves the invariant inductive it requires every state
of its own search of `L` to meet it, and where z3 establishes the refinement it requires its
own search (R6a) to agree. Of the dump's 721 pairs 702 have an invariant, the
bounded check is compared on 394 (155 refine by it), z3 runs on 162 and establishes 80 for any
number of rows, 2 with an inductive invariant too weak where the search passes; no line
differs. Six faults planted in the lines are each reported: Rust's bounded check accepting an
invariant a step leaves, missing an initial state outside it, missing the step of the weak
invariant that fails, the invariant read negated, z3 establishing a refinement the search
refutes, and z3 proving inductive an invariant a reachable state breaks. Planted in the Rust
code (`RDRA_LEAN_REFINES_PLANT=refines_inv_open`, `refines.rs::planted_open`), a bounded check
that skipped its closure made lines of the dump differ, each in the steps that
leave the invariant; a lifting of `H`'s step that dropped its guards is caught by the
translation validation on `inv_guard` and `inv_weak` (`core/tests/refines_inv.rs`), the second
only on a state no search reaches.

*What remains.* Lean decides `H`'s properties under `WF_vars(Next)` alone: a `.fair(...)` is
not in the deep model, as `refines` drops it too (R13). The comparison holds the verdicts on
the dumped models only, each graph checked by `Graph.ok` against `Model.succ`; that the Rust
dump's `Model.props` is the property the model states rests on the translation in
`core-root/semref/interp/deep.rs`, read apart from the build, and on the engine's verdicts agreeing with
Lean's on every dumped property (`deep-check`), not on a proof.

## The example

`RefinementExample.lean` writes the `Place` protocol in the action model. `H` has one
variable, the order (`false` draft, `true` placed), and the action `place`. `L` adds a request
flag (`false` idle, `true` waiting) and two actions: `send` (idle and draft to waiting), mapped
to `stutter`, and `ack` (waiting to idle and placed), mapped to `place`.

- `RefinementExample.lean::refines`: `L ⊑ʳ H` by P1, with the invariant "waiting implies
  draft". (a) for `ack` needs the invariant: `ack`'s guard (waiting) implies `place`'s guard
  (draft) only on it.
- `RefinementExample.lean::variant`: the measure "1 while idle, 0 while waiting" is a variant,
  by P3.
- `RefinementExample.lean::placed_after_ack`: `after(place).assert(order = placed)` on `H`
  holds of every `ack` step of `L` that changes the order, by R3a.

## Not proved, and future work

- **The deep instance.** `Deep/Refines.lean` relates two deep models by a column projection
  through a computed check on the reachable states (above), not by a syntactic condition on
  the use cases under which `Model.succ` of `L` maps onto that of `H`. With such a condition
  each use case of `Core₅` would be an `ActSys` action per binding, P1 would apply without a
  search, and the check would be local per action. This is future work.
- **Computed columns.** P1 covers `f` a projection only. R6 covers any `f`, but the per-step
  condition is then not local per action.
- **The relation to the code.** The theorems do not read the Rust code. `refines` is held to
  the Lean checker on the dumped pairs only, and that its projection of built states is the
  Lean projection of deep states rests on the decoding `deep-check` compares, which is read,
  not proved.
- **What the implementation leaves for later.** A `.fair` verdict of `H` (R13, which needs a
  correspondence between the instances of the two models), a variant beyond counts of rows,
  `.fair` in the deep embedding (Lean decides `H`'s properties under `WF_vars(Next)` alone),
  a property of `H` with a comparison of two entities' columns in the Lean comparison (outside
  the deep fragment, so a pair whose `H` has one is not compared), computed columns, and maps of `H`'s
  propositions, split use cases and events, of a split use case of `L` to a step of `H`, and of
  the clock (a read of `now` in either model is refused). Of the invariant (R6): a condition across
  two entities; the variant and the side conditions of the liveness transfer checked per action
  on the invariant (Lemma P3 with `I`) rather than on the search, so that liveness, too,
  transfers for any number of rows; the transfer of `H`'s `after` assertions and temporal
  properties for any number of rows, which `prove` does not prove; and the claim for every Int
  range, which needs Lemma U of z3.md held for both builds. Of the checks `verify` leaves to
  the refinement: an `after` assertion (it needs the rows a step of `L` binds to be the rows
  the matched step of `H` binds, and, for D17's steps that leave the image unchanged,
  `ImageMoves`), the rules the keys add, quantifiers, `@check` rules and rules over two
  entities, which `same_checks` does not compare yet; and the proof of a rule left to the
  refinement, which Corollary R2∞ would replace when the invariant establishes the refinement
  for any number of rows and z3 proves `H`'s rule.

## Open questions

- **How general is `f`?** Projection only, or computed columns, such as "Placed iff an ack was
  received"? R1 to R15 hold for any `f`; only P1 to P3 need a projection. A computed column
  loses the per-action locality of (B).
- **Many-to-many steps.** One step of `L` may complete two steps of `H` (batched acks), and one
  step of `H` may be split across actors. Definition R maps a step to at most one step. A step
  of `L` that maps to a path of `H` would need `g : A_L → List(A_H)` and a trace version of
  (R-step); R1, R2 and R4 extend to it directly, R14 does not without a condition on the
  intermediate states.
- **Relation to split use cases.** D10 (`Coreₛ`) runs one use case as `k` steps with run marks.
  Take for `f` the map that reads a row with a pending run as it was before the run, and for
  `g` the map that sends the last step to the use case and the others to `stutter`. That this
  `f` meets (R-step) is not proved here; if it does, a split use case is an instance of
  Definition R. Whether the checker should describe it that way, and share one check, is
  open.
- **Codegen.** The low-level model could drive conformance tests of the protocol
  implementation, with `H` as the oracle through `f`: R4 says every trace the tests
  observe must map to a trace of `H`.
