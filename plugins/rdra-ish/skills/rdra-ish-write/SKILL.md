---
name: rdra-ish-write
description: >-
  Write or extend .rdra model files from requirements, one refinement stage at a time:
  scope, BUC skeleton, screens, data touchpoints, API and access, entity structure,
  lifecycle, rules. Use when the user asks to model a system, screen, entity, state
  machine, event, condition, or rule in RDRA or the RDRA-ish DSL, to start a model or
  take it to its next stage (rdra-ish next), or asks for the syntax of a declaration or
  predicate. To add one new BUC, use rdra-ish-buc-create; to change a BUC a file already
  holds, use rdra-ish-buc-update.
license: MIT
---

Model one refinement stage at a time: a guessed column, endpoint, or state machine reads as a
decision to reviewers. `src/` stands for the model's root directory in every command below.

## Steps

1. Find the model root and its stage. `rdra-ish next src/` prints each BUC's stage and the
   gaps that block the next one; `rdra-ish next src/ --buc <BucId> --format json` gives
   the next stage's `asks` and `gaps`.
2. Load the step file of that stage (table below). If the stage is unclear, read the
   previous, current, and next step files, classify, then keep one.
3. Interview the user before you add anything ([Asking](#asking)).
4. Edit the fewest `.rdra` files. Place each declaration as `references/layout.md` says.
   Add `nfr`, `quality`, `constraint`, `goal`, and `adr` at any stage once the source gives
   them, scoped with `applies_to`, `qualifies`, `constrains`, `achieves`, or `decides`.
5. Run the step file's validation. Before handoff, also run `rdra-ish lint src/` and
   `rdra-ish fmt --check src/`.
6. When the step's conditions hold, go on to the next step file only if the source already
   gives that stage's facts. Otherwise stop, and list what is open as questions.
7. In the handoff, paste the `bounds:` line and the last line of `check` exactly as printed,
   in a code block; never paraphrase them as "OK".

## Asking

1. Collect the questions: the `asks` and `gaps` of step 1 and the `## Ask` of the step file.
   Drop each one that the request, the code, or the model already answers.
2. Order them by how much of the model the answer moves. First, what adds, splits, or removes
   a BUC, a use case, an entity, or a system. Then who or what starts a use case, how many
   rows of one entity belong to one of another, and what one call changes together. Last,
   what only fills in a name, a type, or a label.
3. Ask one question in a message. Give the answer you expect and what it puts in the model,
   so that the user can say yes or correct it:

   > Can one order be paid in several payments? I expect no: one `Payment` for each `Order`
   > (`1:1`). If yes, it is `N:1`, and the order needs a state for "partly paid".

4. Read the rest of the list again after each answer, and drop what it settled. Stop when
   what is left changes only names and labels, and ask those together.
5. Your guess is no answer. Where the user says to decide, model the guess and list it as an
   assumption in the handoff. Where nobody answers, leave it out of the model and list it as
   an open question.

## Stages

<!-- stage-spec: skill-table -->
| Stage | Concern | Main question | Add |
|---|---|---|---|
| 0 Scope sketch | Biz intent | What business area are we modeling? | `business`, rough `buc`, `belongs`, candidate `actor`, optional `requirement` and `motivates` |
| 1 BUC skeleton | Biz value | Who gets value from each BUC? | `performs`, `contains`, rough `usecase`, `flow` / `step` when order matters |
| 2 Screens | Biz actor boundary | What does the actor see and do in each use case? | `screen`, `displays`, `navigates`, optional `field` |
| 3 Data touchpoints | Biz object touchpoints | Which data objects does each use case touch, and which does each screen show? | coarse `entity`, CRUD predicates (`creates`, `reads`, `updates`, `deletes`), `shows`, optional `maps_field` |
| 4 API and access boundary | Tech system boundary | Which use cases work through an API, which system owns it, and which permission and medium does the work need? | optional `api` / `invokes`, `dto`, `system`, `permission`, `medium`, `has_permission`, `requires_*` |
| 5 Entity structure | Tech data design | What structure and ownership does the data need? | columns, `@pk`, `variation`, `relate`, cardinality, optional `owns` / `coordinates` |
| 6 Lifecycle | Tech lifecycle design | Which states and event-triggered BUC entries are reachable through the BUCs? | `Enum`, `Bool`, `@null`, `event`, `transitions`, `raises`, `triggers`, `timer`, `sets`, `condition` |
| 7A Local guardrails | Tech-enforced rules | Which simple states or facts must never co-occur? | `forbidden`, `exclusive` over Enum / Bool / nullable axes |
| 7B Local obligations | Tech-enforced rules | Which reachable states imply or require other facts? | `invariant`, narrow `required` |
| 7C Advanced rules | Tech-enforced rules | Which comparison or cross-entity facts are reviewable from the abstract state space? | comparison propositions, multi-entity `forbidden` / `invariant` |
<!-- /stage-spec -->

## References

- `references/00-scope.md`, `references/01-buc-skeleton.md`, `references/02-screens.md`,
  `references/03-data-touchpoints.md`, `references/04-api-access-boundary.md`,
  `references/05-entity-structure.md`, `references/06-lifecycle.md`,
  `references/07-rules.md`: one step file per stage (7A to 7C share `07-rules.md`).
- `references/layout.md`: files, where each declaration goes, who performs a use case.
- `references/syntax.md`: declarations, predicate signatures, common mistakes.
- [Service patterns](https://github.com/manji-0/rdra-ish-dsl/tree/main/samples/patterns): a small
  verified model for each of 22 patterns, such as a saga, an outbox, an idempotency key, a job
  queue, and a follow graph. Start from the one that fits.
