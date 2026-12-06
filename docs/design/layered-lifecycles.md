# Layered lifecycles: protocols written over the app

<!-- derived-from ../theory/refinement.md -->
<!-- constrained-by ../language-reference.md#refinement-between-two-models-refines -->
<!-- constrained-by ../incremental-modeling.md#principle -->

Status (2026-12-07): design, with milestone 1 built (#724, see [Milestone 1](#milestone-1-the-overlay)) and milestone 2 built ([Milestone 2](#milestone-2-requests-and-bounded-retry)):
the overlay, `rdra-ish refines --print-elaborated`, the non-vacuity checks of D5, requests as
delta entities and `.retries(n)` with its derived variant. Chains (D10), protocols attached by
contract and the OIDC peer are not built. It extends `refines` (#683) and the parties of #686.

A model states a use case as one atomic step. The protocols under it take several steps: an
HTTP request is sent, handled and answered, and an OpenID Connect sign-in redirects, issues a
code and exchanges it. This note defines the end state for writing those lower layers over the
app layer, and the order in which to build it.

## Contents

- [Where things stand](#where-things-stand)
- [The end state](#the-end-state)
- [A layer is added later](#a-layer-is-added-later)
- [Decisions](#decisions)
- [Milestone 1: the overlay](#milestone-1-the-overlay)
- [Milestone 2: requests and bounded retry](#milestone-2-requests-and-bounded-retry)
- [Later milestones](#later-milestones)
- [Evidence](#evidence)
- [Open questions](#open-questions)

## Where things stand

- **`refines` checks one model against another.** It checks every reachable step of a
  protocol model `L` as a step of the app model `H` or a stutter, then transfers `H`'s rules,
  `after` assertions and temporal properties to `L`
  ([language reference](../language-reference.md#refinement-between-two-models-refines)).
- **`L` restates all of `H`.** Every entity, column and use case of `H` is written again in
  `L` and mapped by hand, including the identity maps (`RefinesUnmapped` otherwise).
- **The map is a projection.** A mapped column must have the same values and default on both
  sides (`RefinesDomainMismatch`).
- **One `refines` per model, one hop of transfer.** A model that refines a model that refines
  `H` gets only the middle model's own rules. `H`'s rules are not carried two hops.
- **Not mapped yet:** `now`, and `H`'s split use cases, events and propositions
  (`RefinesUnsupported`).
- **OIDC is a peer layer.** `samples/microblog-oidc` puts the OIDC layer and the app layer in
  one model, and the app's guards read the session and the token. The two sides are parties
  (#686). Checking them apart is #682.
- **API contracts are metadata.** `auth`, `idempotency` and `mode` on an `api` do not change
  the lifecycle.

## The end state

A system is a stack of lifecycles related in two ways:

```
            app model H                       Member.session   Post.status
   ┌───────────────────────────────┐
   │ SignIn   SignOut   Publish    │
   └──────▲─────────────────▲──────┘
          │ overlay          │ overlay (vertical: one step, several steps)
   ┌──────┴───────┐  ┌───────┴──────────────────────────────┐
   │ OIDC sign-in │  │ HTTP: Send ─▶ Handle* ─▶ (Reject)     │   * commit step ↦ Publish
   │ (party OP/RP)│◀─┤ Handle reads the token (horizontal)   │
   └──────────────┘  └──────────────────────────────────────┘
```

- **Vertical: an overlay.** A lower layer is written as a delta over the upper model: it adds
  columns, entities and use cases, and says which upper use case its steps implement. The
  tool elaborates the full lower model and its refinement map, and the existing `refines`
  checker decides it. The upper model's rules are written once, decided on the small upper
  model, and transferred down.
- **Horizontal: peers.** Lifecycles that run beside each other, such as the OIDC session and
  the app, stay one transition system with parties. Guards read across parties. #682 checks
  the two sides apart.
- **Reusable protocols.** A protocol, such as an HTTP exchange with retry and timeout, is
  declared once and attached to many use cases. The contract of an `api` (`auth bearer`,
  `idempotency`, `mode async`) chooses its variant.
- **Chains.** An overlay of an overlay transfers the top model's results to the bottom
  through the composed map (Theorem R5). A chain is written with no new syntax: the file an
  `overlays("...")` names may itself hold an `overlays("...")` block, so `http.rdra` holds
  `overlays("app.rdra")` and `tcp.rdra` holds `overlays("http.rdra")`. Each file is elaborated
  over the whole model of the one it names, and its verdict is that one link; the top model's
  results reach the bottom by composing the links' maps. Milestone 1 reads one link and refuses
  the others (`OverlayUnsupported`).
- **Conformance.** A lower model drives conformance tests of the protocol code (#590), with
  the upper model as the oracle.

## A layer is added later

Incremental modeling adds detail only when it answers the current question
([incremental modeling](../incremental-modeling.md#principle)). A lower layer is such detail:
the app model is written, reviewed and verified first, and the HTTP or OIDC layer comes after
it, often much later, and possibly by someone else. So a layer is a retrofit:

- **The upper model does not change.** It does not name its overlays, and nothing in it is
  written for a layer that may come. Adding an overlay, or deleting one, leaves the upper
  model's files and verdicts as they were.
- **The upper model need not anticipate the layer.** An app model with no notion of signing
  in takes an OIDC overlay: the overlay adds the session as a delta entity, its sign-in and
  sign-out as delta use cases, and the check as a guard on the use cases that need it
  ([D11](#decisions), [Evidence](#evidence)).
- **The upper model keeps evolving.** The overlay names only what it adds and what it
  implements. A use case, column or rule added to the upper model later reaches the overlay
  through the derived map without an edit to it. An overlay breaks only when a name it
  implements or reads goes away, and then it says which.
- **It is a stage of the flow.** The stage map gains a stage after the rules, "protocol
  layers", with `next` asking which use cases run over which protocol once a BUC's
  lifecycle and rules are stable.

## Decisions

| # | Decision | Chosen | Not chosen, and why |
|---|---|---|---|
| D1 | The foundation | An overlay: a delta over `H`, elaborated to a plain `L` and a `refines` block. | Split use cases (D10) as the refinement. A split use case reads its guards on the first step only, so it cannot say where a check really happens (the bug class of the [probe](#evidence)); a failed guard waits and cannot be refused; its earlier steps write columns `H` sees, so its map is not a projection. A product operator is the horizontal relation and does not give one step as several. |
| D2 | The upper use case in `L` | An implemented use case is hidden. Its implementation replaces it. A use case with no `implements` is inherited and maps to itself. | Keeping it. The atomic path would stay in `L`, and the refinement would say nothing about the protocol. |
| D3 | Guards and effects of the commit step | The commit step inherits the effects of the use case it implements (transitions, `sets`, creates and deletes). It inherits none of its guards: the overlay states where each check happens. | Inheriting guards. The refinement would then hold by construction and miss a check that is made only on the client. |
| D4 | The other steps | They write delta columns and delta entities only. This is checked when the overlay is read. The map stays a projection, and these steps are stutters that need no comparison (Lemma P2). | Allowing them to write `H`'s columns. The map would no longer be a projection, which loses the per-action check and the proof for any number of rows. |
| D5 | Non-vacuity | The overlay is checked on `L` itself, on a complete search: every commit step runs (`NeverRuns`), and no request stays in flight for ever (`Deadlock`, `@end`). A search that stops at a cap reports neither: it may not have reached a commit step, and a state it did not expand has no step. | Relying on transfer. `can_reach` and the absence of deadlocks do not transfer, so an `L` whose commit never runs refines `H` trivially. |
| D6 | Liveness | The user writes `.variant`, or liveness is decided on `L` directly. A variant is derived only for a protocol without refusal or retry. | Always deriving one. A send lowers the count of idle requests and a refusal raises it, and both are stutters, so no count falls on both (P3). Bounded retries, a delta counter, can make one fall. |
| D7 | In-flight state | Milestone 1 keeps one in-flight column per row. The end state makes a request a delta entity keyed to the row, so a row can have several requests, two clients and duplicates. | A column only. It cannot model two requests on one row, a duplicate after a retry, or a request before the row is created. |
| D8 | Timeouts and expiry | A free step with no `now` (`Timeout`: sent to idle). This is sound for safety. Liveness needs D6's retry bound. | Mapping `now`. `refines` rejects `now` on both sides today, and the free step needs no clock. |
| D9 | OIDC | An overlay whose rows are all delta: the session, the grant, the code and the tokens are delta entities with the OP and the RP as parties, every OIDC use case is a delta use case that writes only them (a stutter of `H`), and the use cases that need a signed-in member gain the token check by D11. Within the overlay it is a peer of the app, as in `samples/microblog-oidc`. If `H` already says "signed in" (a `Member.session` column), the overlay implements `H`'s `SignIn` and `SignOut` with its exchange and expiry, and a rule on `L` ties that column to the session and the token. | A computed map from the session and the token to `signed_in`. It needs `H` to have said "signed in" first, which a retrofit cannot ask of it. Expiry, revocation and refresh are steps of their own, and a computed map loses the per-action check (refinement.md, open question 1). It stays an option for an `H` that has the column. |
| D11 | What an overlay may add to an inherited use case | Guards (`applies_to`) and effects on delta columns. A guard only removes steps, so the step is still one of `H`'s, and a delta effect is invisible to the map. This is how a layer adds a check `H` never stated. D5 then catches a guard that leaves the use case unable to run. | Effects on `H`'s columns, which would change what the use case does in `H`'s terms: that is `implements` with a commit step, where D3 applies. |

| D10 | Several layers | A chain of overlays, with transfer through the composed map. | Several `refines` in one model. One model would then refine two models, which the theory does not cover. |

| D12 (proposed: awaiting the owner's confirmation) | Bounded retry | `.retries(n)` after the `.commit(C)` bounds the requests of that `.implements(U)` to `n + 1` per row of `E`, the entity of `U` that the request entity `R` has a mandatory N:1 key to. The elaboration adds `E.<u>_tries: Enum(t0, ..., t{n+1})`, moves it up on each step that creates `R`, sets it back to `t0` on `C` with no guard, and derives the `.variant` from it and from the order of the values of the layer's `Enum` columns along the stutters' arms. The bound caps the requests sent, not those lost. A written `.variant` replaces the derived one. | A bound on losses or timeouts (`.lossy(n)`): the tool would have to tell a step that loses a request from one that answers it. A counter the user writes: the user would also have to write the variant, which is what D6 leaves to the tool. A counter on `R`: a retry is a new row, so no row of `R` sees two attempts. A guarded reset on `C`: the source guard of the reset arm would stop `C` from handling a duplicate after the reset, which hides the duplicate a test must see. |

## Milestone 1: the overlay

**Scope.**

- An overlay file names `H` and holds only delta columns, delta entities, delta use cases,
  and `.implements(U).by(S, ...).commit(C)`, which names the steps that implement `H`'s use
  case `U` and the step `C` that commits it:

  ```rdra
  overlays("app.rdra")
    .implements(Publish).by(SendPublish, HandlePublish, RejectPublish).commit(HandlePublish)
  ```

  An entity with the name of an entity of `H` adds columns to it. A layer that implements no
  use case, and only guards `H`'s and adds state of its own, writes `overlays("app.rdra")`
  alone.
- The tool elaborates `L = H ⊕ delta` and the `refines` block: the identity map on everything
  `H` declares, `C` to `U`, the other steps of `by(...)` as stutters, and a delta `.variant`
  or `.invariant` passed on as written.
- `rdra-ish refines --print-elaborated` prints the plain `L`. The existing checker and its
  documentation remain the semantics.

**Rules.** D2 to D5 and D11: `U` is hidden; `C` inherits `U`'s effects and none of its
guards; the other steps write only the delta; an inherited use case gains only guards and
delta effects; every `C` runs, and no in-flight value is a dead end. `H` is read as it is:
the overlay needs no edit of `H`, and `H`'s own `check` and `verify` are unchanged by it.

**Excluded.** Split use cases of `H`, events, `now`, request entities (D7), derived variants
(D6), computed maps (D9), and transfer over several hops (D10).

**Acceptance.**

- `samples/formal-verification/refines_order_protocol.rdra`, rewritten as an overlay of
  `refines_order.rdra`, gives its `// expect refines` lines unchanged.
- The Publish probe of [Evidence](#evidence), as an overlay, gives `OK` with the check on the
  handling step, and without it the same `RefinesStep` trace: `SignIn`, `SendPublish`,
  `SignOut`, `HandlePublish`.
- An overlay whose commit step can never run fails with `RefinesNeverRuns`.
- An overlay with a reached state no step leaves, where `H` can move, fails with
  `RefinesStuck`.
- The retrofit probe of [Evidence](#evidence), as an overlay over an app model with no
  session: `OK`, with `H`'s `after(Publish)` and `stable` property transferred, and `H`'s
  files unchanged.

**As built.** The language reference has the [syntax, rules and
diagnostics](../language-reference.md#a-protocol-layer-written-as-a-delta-overlays) and the CLI
reference the [`--print-elaborated` flag](../cli-reference.md#refines).

- `overlays(...)` is read by the code that reads `refines(...)`; the block carries a layer, and
  `Pair::build` derives the identity map of each entity and column with a state variable of `H`,
  maps each use case the block does not name by name when `H` has steps of it, and makes it a
  stutter otherwise. The checker is the one of `refines`.
- The loader reads `H` with the overlay (`layer::load`) and builds `L` from their items
  (`layer::elaborate`) before the model is built. `H`'s `refines(...)` block, `usecase U`, the
  guards of `U` and `after(U)` are not in `L`; every other use of `U` names `C`. `H`'s items keep
  their own source, so a diagnostic about `H` points at its file and the overlay's at the
  overlay's.
- D4 is read off the overlay's text: a `transitions`, `chooses`, `sets`, `drives`, `creates`,
  `deletes`, `links`, `relinks` or `unlinks` that writes a column or an entity `H` declares is
  `OverlayEffect`.
- D5 is checked by `rdra-ish refines`, on a complete search: `RefinesNeverRuns` for a commit step
  no step of the search takes, and `RefinesStuck`, R15's deadlock condition, for a reached state
  no step leaves whose image `H` can move. They are errors of the overlay, and nothing
  transfers from one that has them; the printed `refines(...)` block, run as a plain model, does
  not ask for them. A search that stops at a cap (`--max-states`, `--memory`) reports neither,
  since it may not have reached a commit step and a state it did not expand has no step; the
  run says the search stopped.
- `--print-elaborated` prints `L` as one flat list of declarations (comments are not kept) and the
  `refines(...)` block with the whole mapping written out. A model with modules or imports is
  refused.
- Not in the first milestone: an implemented `U` that `H` invokes, raises or is triggered by, or
  marks with `in_run`; a key column added to an entity of `H`; an overlay whose `H` is itself an
  overlay (`OverlayUnsupported`).

## Milestone 2: requests and bounded retry

<!-- constrained-by #decisions -->

It lifts the exclusion of request entities (D7) and of derived variants (D6) for a protocol whose
retries are bounded (D12).

**Scope.**

- A request is a delta entity with a mandatory N:1 key to a row of an entity of `H` that the
  implemented use case updates. A step of `.by(...)` creates it, so a row can have several
  requests in flight, and a duplicate after a retry is a second row. The commit step binds the
  request and, through the key, the row it belongs to. This needed no change of the elaboration:
  milestone 1 already elaborates a delta entity, and the key joins the two rows of a step.
- `.retries(n)`, after the `.commit(C)` of an `.implements(U)`, says at most `n + 1` requests are
  sent per row:

  ```rdra
  overlays("refines_order.rdra")
    .implements(Pay).by(SendPay, TimeoutPay, HandlePay, ReplayPay).commit(HandlePay).retries(2)
  ```

- The elaboration adds the counter `E.<u>_tries` and its writes as ordinary items, and, when the
  block writes no `.variant`, the variant D12 derives. `--print-elaborated` prints all three.

**The derived variant.** Let `rank(x)` be the length of the longest path from the value `x` of an
`Enum` column the layer adds along the arms that the stutters of every `.implements` of the block
write on that column, and let a row weigh the sum of its columns' ranks. For each `.retries`, let
`w` be one more than the weight of a new row of its `R`. The variant is, summed, `w` times the
tries left on each row of `E`, plus the weights of all rows. A send spends a try (`-w`) and adds a
row (`w - 1`); every other stutter moves a row along an arm, to a lower rank. So every stutter
lowers it when the arms have no cycle and each stutter moves a row along them. An `.implements`
with no `.retries` in the same block takes part through its arms: a send and an acknowledgement
on a column (`idle -> waiting`) is ranked like a request, so it needs no variant of its own. The tool does not rely on that: `rdra-ish refines` checks the
variant on every stutter step of its search, as it checks a written one (R14′), and a stutter
that does not lower it is `RefinesVariant` with its trace.

**What a check finds.** These are the acceptance cases, in `tests/overlays_cli.rs`:

- The sample `samples/formal-verification/refines_order_retry.rdra`: Pay as requests, up to three
  per order, a client timeout and a duplicate the server answers without paying. `OK`, and both
  liveness properties of `refines_order.rdra` transfer.
- A retry that resends the same row (`timed_out -> sent`) escapes the counter:
  `RefinesVariant`, and no liveness transfers.
- A server that pays any request it receives pays a duplicate after `Confirm`: `RefinesStep`,
  with two requests of one order in the trace.
- A server that pays again on a duplicate of a paid order refines `H` (`Pay` may run on a paid
  order), but the step leaves the image where it was, so no liveness transfers (R14′).
- A network that loses every try leaves the order unpaid where `H` can pay it:
  `RefinesStuck`. The bound caps the requests sent, not those lost.

**Bounds.** A row needs `n + 1` rows of `R` to send all its tries. With fewer, a row whose
requests used up the slots sends no more, and `check` and `verify` report the counter's last
values unreached (`Witness_*`) or the row stuck (`Deadlock_*`). Give `R` `(n + 1)` slots per row of
`E` (`--instances PayRequest=3`).

**Not in this milestone.** A use case that creates its row (`OverlayRetry`); a request keyed to
two rows; a bound on losses; requests across two `.implements`; `.retries` on a split use case
of `H`.

## Later milestones

In this order. Each one lifts one exclusion of milestone 1.

1. **Requests as delta entities, with bounded retry** (D7, D6, D12). Built: see
   [Milestone 2](#milestone-2-requests-and-bounded-retry).
2. **Transfer over several hops** (D10). Compose the maps along the chain, so the top model's
   rules reach the bottom. The check of each link already works.
3. **Protocols attached by contract.** A `protocol` declaration, attached with
   `over(Api, Protocol)`, generates the `implements` of each use case that invokes the API.
   `auth bearer` adds the token check to the handling step, and `idempotency` and `mode`
   choose retry and asynchronous answers. This needs `H`'s split use cases to map, which
   `refines` rejects today.
4. **OIDC as a retrofit** (D9). `samples/microblog-oidc` split into an app model with no
   sign-in and an OIDC overlay over it, with the HTTP overlay below that; and the stage
   "protocol layers" in the incremental-modeling flow and `next`. The rule that ties the session to the
   token is checked by search at the bounds; across two entities `.invariant` is not proved
   for any number of rows yet.
5. **Computed maps,** only if the column D9 keeps proves costly.

## Evidence

Probes run with `rdra-ish refines` on main at `4891a602`, 2026-12-05.

- **An HTTP layer under `Publish`.** `H`: `Member.session` (out, signed_in), `Post.status`
  (draft, published), `Publish` guarded by the author being signed in. `L`: the same, plus
  `Post.req` (idle, sent), `SendPublish` and `RejectPublish` (stutters) and `HandlePublish`
  (maps to `Publish`).
  - With the session checked on `HandlePublish`: `OK`, and `H`'s `after(Publish)` transfers.
  - With the check on `SendPublish` only: `RefinesStep` with the trace `SignIn`,
    `SendPublish`, `SignOut`, `HandlePublish`. The session ended between sending and
    handling.
- **Auth added to an app that has none.** `H`: `Post.status` and `Publish`, no session, an
  `after(Publish)` assertion and a `stable` property. `L`: `H` plus `Member.session`,
  `SignIn` and `SignOut` as stutters, and the session as a guard on `Publish`: `OK`, and
  both of `H`'s checks transfer.
- **A wider session column.** Adding `authorizing` to `L`'s `Member.session`:
  `RefinesDomainMismatch`.
- **Two hops.** A model refining the protocol model of the first probe, or one refining
  `refines_order_protocol.rdra`: the refinement holds, and only the middle model's own rules
  transfer.

## Open questions

- **One step of `H` as several commits.** A batch that commits two upper steps at once needs
  a step of `L` mapped to a path of `H` (refinement.md, "Many-to-many steps").
- **Split use cases as overlays.** Whether API transaction groups should themselves be
  elaborated as an `implements`, so the two share one checker.
- **Code generation.** How the elaborated `L` and its map drive the conformance tests of #590.
