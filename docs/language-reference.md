# Language reference

This is the reference for the `rdra-ish` DSL. One model runs from why a system exists to how
its data changes. You declare each element once as a typed instance and connect elements
with predicate calls. `check` and `lint` find gaps across layers, and every diagram, table,
and export is a projection of the same model. The [CLI reference](./cli-reference.md) says
what each command does with it.

A source file (`.rdra`) holds an optional `module` declaration, `import` declarations, and,
in any order, instance declarations, entity bodies, predicate calls, and rules (`forbidden`,
`invariant`, `required`, `exclusive`, `after`, `property`). The kind `constraint` is
something else: an NFR-style guardrail (see [Requirements and traceability](#requirements-and-traceability)).

Each construct below gives its syntax, its meaning, its rules and diagnostics, and an
example. A diagnostic named here is an `error` unless it says otherwise.

## The review spine

<!-- derived-from ./rdra-ish-interpretation.md#basic-stance -->

Each layer is explained by the layer before it and answers one review question. The sections
follow the same order.

| Layer | Kinds | Review question | Section |
|---|---|---|---|
| Requirements and traceability | `goal`, `requirement`, `adr`, `nfr`, `quality`, `constraint` | Why does this exist, and which quality bar applies? | [Requirements and traceability](#requirements-and-traceability) |
| Business | `business`, `buc`, `flow`, `step`, `timer`, `medium` | Which business value does it serve, in what order? | [Business layer](#business-layer) |
| Interaction | `actor`, `usecase`, `screen`, `field`, `event` | Who does what, on which screen, and what does it cause? | [Interaction layer](#interaction-layer) |
| System boundary | `system`, `extsystem`, `api`, `dto`, `permission` | Which boundary owns the operation, and who may call it? | [System boundary](#system-boundary) |
| Data | `entity`, `variation`, `condition` | What is stored, and how is it related? | [Data layer](#data-layer) |
| Lifecycle and rules | `transitions`, `chooses`, `sets`, `drives`, `links`, the rules, `after(...).assert(...)`, `property` | Which states are reachable, and which are forbidden? | [Lifecycle](#lifecycle), [Entity state constraints](#entity-state-constraints) |

A kind is part of the language only when some review output reads it; the
[kind index](#kind-index) names that output.

---

## File structure and comments

`//` starts a comment that runs to the end of the line. `/* ... */` is a block comment that
ends at the first `*/`, so block comments do not nest. A `#` line comment is a parse error: replace it with `//` (see the [changelog](../CHANGELOG.md)).

---

## Modules and imports

```rdra
module shared.actors

import shared.actors                // every name, in flat scope
import shared.actors as a           // names under the alias: a.Staff
import shared.actors.{Staff}        // one name, in flat scope
import shared.actors.{Staff as S}   // one name under a local alias
```

- `module <path>` declares the file's dotted module path, unique across the loaded files.
- An import names a module, not a file: a loaded file that declares `module <path>` answers it,
  whatever it is called. A module no loaded file declares is `UnknownImportModule`, whose hint
  lists the loaded files that declare a similar module.
- `as <alias>` keeps the names out of flat scope. A `{Name as Local}` hides the original name.
- Two flat imports that bind the same local name and the same kind to different modules are an
  error. The same id of different kinds may coexist (an imported `event Capture` beside a local
  `usecase Capture`); write `kind::Id` to pick one.
- The same id may be declared in different modules; tell them apart with aliases. Redeclaring a
  kind and id in one module, or in one file without a module, is an error.
- Visibility is per file: only a file with an `import` becomes a closed scope. Files without
  imports resolve bare names across every loaded file.
- One `as` alias for two modules is `DuplicateAlias`.

**Loading.** The CLI and the LSP merge every `.rdra` file reachable from the inputs into one
model. An import resolves first by the `module` lines of the loaded files. A file not loaded
yet is found by path: `import a.b` loads `a/b.rdra` from the include paths, which are the
parent and grandparent of each input file after symlinks are resolved. Load the directory when
a module's file is named otherwise. `rdra.toml` does not change resolution (see
[Project manifest](./cli-reference.md#project-manifest)).

---

## Kind-qualified references

A bare id references an instance when it is unambiguous. When one id names several kinds
after all imports are merged, a bare reference resolves by the kind of the slot it is written
in: the one declaration of that id whose kind the slot takes. An actor and an entity may share a
name, because no slot takes both kinds:

```rdra
actor Member "Microblog member"
entity Member "Member account" {
  id: Int @pk
}
performs(Member, SignIn)   // the actor: `performs` takes an actor first
reads(SignIn, Member)      // the entity: `reads` takes an entity second
relate(Post, Member, N:1)  // the entity
```

A bare reference is an ambiguity error (`ambiguous reference`) only where the slot takes more
than one of the kinds that share the id, as `contains(BucOrder, Cancel)` with a `usecase
Cancel` and an `api Cancel`, since `contains` takes both. Prefix the kind to pick one; the
prefix is allowed anywhere:

```rdra
contains(BucOrder, usecase::Cancel)
raises(usecase::Cancel, event::Cancel)
```

A slot that takes none of the kinds keeps the error of a bare name it cannot read. The slot of
each argument is the predicate's signature (see
[Relationship predicates](#relationship-predicates)); a chain method's argument takes what the
method reads (`.when(..)` a condition, `.fair(..)` a use case, `.via(..)` a use case or an
entity); `Entity.column`, `.along(..)` and `@per(..)` take an entity. The language server's go
to definition, references, rename, hover and code lenses read each name as the analysis
resolved it.

---

## Instance declarations

```
<kind> <Id> "Label" [description "Text"] [clauses...]
```

- `<kind>` is one of the [kind index](#kind-index).
- `<Id>` is unique within its kind; UpperCamelCase by convention (`lint` `naming-id`).
- `"Label"` is the display string of diagrams and lists.
- `description` is stored on every kind. `diagram` writes it as a `%% desc <id>: <text>`
  line after the node.

### Metadata clause values

A metadata clause is a keyword and one value: `description`, the requirement, ADR, NFR, goal,
and constraint clauses, the API contract clauses, the field clauses, and the use case review
clauses. The value is either:

- a quoted string for free text: `rationale "Checkout failures block revenue."`, `target "<=300"`;
- a bare token for one identifier or one number: `priority must`, `metric p95_latency_ms`,
  `target 300`, `slo 99.9`.

Anything else (spaces, `-`, `<`, `%`, non-ASCII text) needs quotes. `fmt` keeps the form
written. The field clause `required` takes only `true` or `false`.

### Kind index

| kind | What it is | Reviewed by |
|---|---|---|
| `goal` | An outcome the requirements serve, with its metric, baseline, target, and window; its description states the problem. | `lint` `goal-unmeasured`; RDRA and requirement diagrams; `list --kind goal` |
| `requirement` | A requirement that motivates BUCs and achieves goals. | `lint` `requirement-untraced`, `requirement-no-goal`; RDRA and requirement diagrams; `list --kind requirement` |
| `adr` | An architecture decision record linked by `decides` to what it affects. | no diagram (a diagram's `omitted:` names `adr`); `list --kind adr`, `adr-impact` |
| `nfr` | A non-functional requirement with measurable quality metadata. | `lint` `nfr-unscoped`; RDRA diagram; `list --kind nfr` |
| `quality` | A quality attribute category (performance, availability, ...). | RDRA diagram (`qualifies`); `list --kind quality` |
| `constraint` | A non-functional guardrail: audit, logging, retention, privacy. | `lint` `constraint-unscoped`; RDRA diagram; `list --kind constraint` |
| `business` | A coarse area of activity BUCs belong to. | RDRA and business diagrams |
| `buc` | A business use case: a unit of business value made of use cases. | `lint` `buc-empty`; RDRA, requirement, business, and context diagrams; `list --kind buc-roles`; every `--buc` scope |
| `flow` | An ordered business narrative inside a BUC, made of steps. | `lint` `flow-empty`, `flow-cycle`; RDRA and flow diagrams |
| `step` | A business-language action in a flow that can cover a use case, API, event, or timer. | `lint` `step-no-cover`; RDRA and flow diagrams |
| `timer` | An RDRA タイマー: a schedule that starts a use case. See [Timers](#timers). | RDRA, usecase, flow, and event diagrams; `lint` `orphan-node` |
| `medium` | A device, terminal, or operation medium. | `csv --kind screen-constraints`; RDRA diagram. `belongs(...).by(...)` records it; no output reads that yet. |
| `actor` | A human who performs use cases. | `check` permission paths; RDRA, context, and usecase diagrams; `list --kind buc-roles`; `csv --kind actor-permission-audit` |
| `usecase` | A concrete interaction that reads and writes entities and displays screens. | `check`; `states`; most diagrams; `csv --kind matrix` |
| `screen` | A UI surface use cases display. | `lint` `screen-no-fields`, `screen-no-transition`; RDRA, usecase, and screen diagrams; `csv --kind screen-constraints` |
| `field` | A screen input or output item that may map to a column. | `lint` `field-unmapped`, `field-unplaced`; `csv --kind business-inputs` |
| `event` | A domain event between use cases and external systems. | `check` event links; `states`; RDRA, usecase, flow, and event diagrams; `export --kind asyncapi`, `tla` |
| `system` | An internal system boundary that groups APIs; its entities are derived from their CRUD. | `check` boundary diagnostics; RDRA and context diagrams; `csv --kind api-matrix`; `next` stage 4 |
| `extsystem` | An external system, reached through events. See [External systems](#external-systems). | RDRA, context, usecase, and event diagrams; `list --kind buc-roles`; `export --kind asyncapi`; `lint` `orphan-node` |
| `api` | An API-layer endpoint a use case invokes: an atomic data-operation boundary with optional HTTP metadata. | `lint` `api-unused`, `api-contract-missing`, `api-contract-incomplete`; `check` API diagnostics; RDRA, flow, and condition diagrams; `csv --kind api-matrix`; `export --kind openapi` |
| `dto` | A request, response, or error payload shape, kept apart from entities. | `lint` `dto-unused`, `naming-dto-field`; `export --kind openapi`, `json-schema` |
| `permission` | An authority assignable to actors. | `check` `requires_permission` against `has_permission`; `csv --kind actor-permission-audit` |
| `entity` | A logical data model: a table-like persistent structure. | `check`; `states`; RDRA, usecase, information, and ER diagrams; `list --kind transition`; `csv --kind matrix`; `export --kind dbml`, `sql`, `json-schema`, `tla`; `lint` `enum-attribute` |
| `variation` | A closed set of values an actor chooses from (an RDRA バリエーション). Types attribute columns; never a lifecycle. See [Variations](#variations). | `lint` `orphan-node`; `check` `UnknownColumnType`, `InvalidVariationValue`; ER, information, and condition diagrams; `csv --kind entity`; `export --kind dbml`, `json-schema`, `openapi`; `list --kind variation` |
| `condition` | An RDRA 条件: variations and a state model that select a business rule. With a `holds` body it guards what it applies to. See [Conditions](#conditions). | `lint` `condition-no-rdra-anchor`, `condition-applied-without-body`, `orphan-node`; `check` `ConditionCombinesWithBody`, `ConditionSecondBody`, `ConditionCombinesAttribute`, `AmbiguousCombinesTarget`; RDRA, condition, and usecase diagrams; `list --kind condition`; `states`, `check`, `export --kind tla`, `verify` read a body as a guard |

---

## Relationship predicates

Predicates connect declared instances by id (kind-qualified when ambiguous).

| Predicate | Signature | Meaning |
|---|---|---|
| `performs` | `(Actor, UseCase \| Buc \| Step)` | The actor performs it. On a BUC, every use case of the BUC with their permissions (see [`api` and the API layer](#api-and-the-api-layer)). |
| `invokes` | `(UseCase, Api)` | The use case calls the API. The API's writes are one transaction of the use case. |
| `request`, `response`, `error_response` | `(Api, Dto)` | The API's request, success, or error payload. |
| `applies_to` | `(Nfr \| Condition, UseCase \| Api \| System)` | An NFR governs the target, or a [condition](#conditions) guards it. |
| `combines` | `(Condition, Variation \| Entity.column)` | Links a condition to a variation or a lifecycle column. Not on a condition with a `holds` body. |
| `holds` | `(Condition, comparison, ...)` | The condition's body: comparisons, AND-ed. At most one per condition. |
| `qualifies` | `(Nfr \| Constraint, Quality)` | The NFR or constraint belongs to the quality category. |
| `constrains` | `(Constraint, UseCase \| Api \| System \| Entity \| Dto)` | The constraint applies to the target. |
| `reads` | `(UseCase \| Api, Entity)` | Reads the entity. Chain methods give the [query shape](#query-shapes). |
| `creates` | `(UseCase \| Api, Entity)` | Creates a row. |
| `updates` | `(UseCase \| Api, Entity)` | Updates a row. Beside `creates` or `deletes` of the same entity it is `ConflictingEffects`: a use case acts on one row of an entity, and on [the rows its keys name](#rows-by-their-role-role) with `.role(role)`. |
| `deletes` | `(UseCase \| Api, Entity)` | Deletes one row; see [Deleting a parent](#deleting-a-parent). |
| `displays` | `(UseCase, Screen)` | The use case displays the screen. |
| `shows` | `(Screen, Entity)` | The screen shows the entity's information. |
| `navigates` | `(Screen, Screen)` | The user moves between screens; see [Screen transitions](#screen-transitions). |
| `maps_field` | `(Field \| Dto.field \| Api.param, Entity.column)` | Maps a field, or a `{param}` of a path, to a column; see [Screen fields](#screen-fields-and-inputoutput-mapping) and [Mapping DTO fields](#mapping-dto-fields-to-columns). |
| `raises` | `(UseCase \| ExtSystem, Event)` | Raises the event. From an external system, the inbound direction. |
| `triggers` | `(Event \| Timer, UseCase \| Buc \| ExtSystem)` | Starts the use case or BUC, or delivers the event to the external system (outbound). A timer triggers only a use case or BUC. |
| `outbox` | `(Event)` | The event is published outside the model; silences the raised-but-unconsumed warning only. |
| `contains` | `(Buc, UseCase \| Flow)`, `(Flow, Step)`, `(Screen, Field)`, `(System, Api)` | Composition. |
| `owns` | `(System, Entity)` | The system is responsible for the entity, before API operations say so. |
| `exposes` | `(System, UseCase \| Event \| Entity)` | Publishes the element; see [Publishing to other models](#publishing-to-other-models). |
| `shares` | `(System, Entity)` | Lets other models name an internal entity (warning `SharedInternalEntity`). |
| `precedes`, `branches`, `excepts`, `repeats` | `(Step, Step)` | Main path, alternative, exception route, loop back. |
| `covers` | `(Step, UseCase \| Api \| Event \| Timer)` | The step anchors the element. |
| `compensates` | `(UseCase, UseCase)` | The first undoes the business effect of the second. Review only; the lifecycle does not read it. |
| `coordinates` | `(UseCase, Entity, Entity)` | The use case keeps a relation across system boundaries consistent; it must invoke an API on each side that operates the entity there. |
| `belongs` | `(Buc, Business)` | The BUC belongs to the business; see [`belongs` context](#belongs-context). |
| `has_permission` | `(Actor, Permission)` | The actor holds the permission. |
| `requires_permission`, `requires_medium` | `(UseCase \| Api, Permission \| Medium)` | The use case or API needs it; see [Access constraints](#access-constraints). |
| `motivates` | `(Requirement, Buc)` | The requirement motivates the BUC. |
| `achieves` | `(Requirement, Goal)` | The requirement serves the goal; several goals allowed. |
| `decides` | `(Adr, Buc \| UseCase \| Api \| System \| Entity \| Requirement \| Nfr \| Constraint \| Dto)` | The decision affects the target. |
| `relate` | `(Entity, Entity, Card)` | An ER relationship that generates key columns; see [`relate` and FK generation](#relate-and-fk-generation). |
| `transitions` | `(UseCase, Entity.column, from -> to)` | A lifecycle edge; see [`transitions`](#transitions-and-the-state-machine). |
| `chooses` | `(UseCase, Entity.column[, value])` | The caller gives the column's value; see [Choosing a value again](#choosing-a-value-again-chooses). |
| `sets` | `(UseCase, Entity.column == value)` | A column effect; see [Value vocabulary for `sets`](#value-vocabulary-for-sets). |
| `drives` | `(UseCase, Entity.column op rhs, true \| false)` | Drives a comparison's truth; see [`drives`](#driving-comparison-propositions-with-drives). |
| `links`, `relinks`, `unlinks` | `(UseCase, Entity, Entity)` | Link, move, or unlink a child; see [Linking](#linking-moving-and-unlinking-an-existing-child-links-relinks-unlinks). |
| `index`, `unique` | `(Entity, column, ...)` | An index with a sort direction or over some rows, a unique set over some rows; see [Indexes over some rows](#indexes-over-some-rows-index-unique). |
| `no_overlap` | `(Entity, column, column)` | Ranges of two rows never overlap; see [Ranges that stay apart](#ranges-that-stay-apart-no_overlap). |
| `after` | `(UseCase).assert(...)` | An assertion on the state each run of the use case leaves; see [Cross-entity constraints](#cross-entity-constraints). |

### Deleting a parent

`deletes(UC, E)` removes one row. What happens to its children depends on the key's
`.on_delete`:

| `.on_delete` | The lifecycle |
|---|---|
| none, `restrict`, `no_action` | The delete is enabled only when no present child names the row, as the database rejects it otherwise (none is the SQL default, which the export keeps). A child the same step deletes, unlinks, or relinks does not count. Each such key whose parent a use case deletes gets the invariant `DanglingKey_<Child>_<role>`: every present child names a present parent (or none, under `.optional()`). |
| `cascade`, `set_null`, `set_default` | Verification does not execute the action. The delete is enabled, and the children stay present and still name the deleted row, where every rule sees them. No `DanglingKey_*`. The warning `DeleteLeavesChildren` names each use case that deletes a `cascade` parent and not the child; add `deletes(UC, Child)` to remove one child row per run. The warning `DeleteLeavesChildKeys` names each use case that deletes a `set_null` or `set_default` parent and neither deletes the child nor moves its key; add `unlinks(UC, Child, Parent)` to clear one child's key per run (the model has no write of a key's default, so `set_default` has no exact counterpart). |

- A step removes one child row per run, so at two instances an Order with two lines still
  blocks the delete, where one SQL statement could remove both.
- A parent with a `@soft_delete` column is marked, not removed: no guard, no `DanglingKey_*`. The
  generated stores set the column (a `Bool`, or a nullable `Date` or `DateTime`) and find the row no
  more. Where a use case writes that column itself, such as `sets(Trash, Draft.trashed_at == present)`,
  the marked row is still present, and `deletes(Purge, Draft)` removes it: it has the guard and the
  rule of any other parent. So has a parent whose marker is of another type.
  Write the guard yourself where a child must keep a live parent.
  `samples/formal-verification/retire_room_soft_delete.rdra` breaks without it, and
  `cancel_trial_hard_delete.rdra` breaks the other way round, on a deleted row a guard needed.
- A pre-existing child of a created parent on a mandatory key starts naming a parent that
  does not exist (`PreExistingChildOfCreatedParent`), so its key gets no `DanglingKey_*`.
  Under `.optional()` the child starts unlinked, and the key gets the rule.
- `.on_update` is not read.
- The SQL export writes the action (`ON DELETE CASCADE`, `SET NULL`, `SET DEFAULT`), so a
  database built from it runs what verification does not: there the children go, or their
  key is cleared or reset. The two warnings above mark each use case where the verified model
  and that database part. Generated Go, Rust, and TypeScript code implements no referential
  action either: it does what the model's delete does (one row) and lists the action as an
  unchecked `OnDelete_<Child>_<columns>` obligation for the implementation to meet.
- A parent that a delete marks draws neither warning: no SQL action fires.
- **A deleted row keeps its keys.** Its columns reset to their base values and each key still
  names its parent. A use case that deletes a row writes none of its columns: a `sets`,
  `transitions` arm, `chooses`, or `drives` of the deleted row is `ConflictingEffects` (a
  `chooses` of a column nothing reads adds no successor, so it is not a write). To delete only
  from some state, guard the use case with a condition (`holds(C, Item.st == closed)`,
  `applies_to(C, UC)`). Only a later step that binds the deleted row reads the key: a step of a
  split use case whose earlier step deleted it (see [Runs of a split use case](./state-derivation.md#runs)).
  The native checker, z3, and the TLA+ export read it the same way.

```rdra
relate(Item, Shop, N:1)
invokes(Cancel, ItemApi)
deletes(ItemApi, Item)
invokes(Cancel, ShopApi)
updates(ShopApi, Shop)
transitions(Cancel, Shop.st, open -> flagged)   // Cancel_2 flags the deleted item's shop
```

### Chain methods

A chain method is a `.name(...)` call after a predicate. Any other name is an `unknown chain
method` error (`UnknownChainMethod`), including the removed `.where(...)` and `.when(...)` on
`belongs`.

| Predicate | Chain methods |
|---|---|
| `belongs` | `.by(...)` |
| `navigates` | `.via(UseCase)`, once |
| `transitions` | `.when(Condition)`, once: guards this arm. `.role(...)`: [the row written](#rows-by-their-role-role) |
| `chooses` | `.when(Condition)`, once, on the form with a value: guards this value |
| `relate` | `.via(...)`, `.optional()`, `.on_delete(...)`, `.on_update(...)`, `.role(...)`, `.key(...)`, `.references(...)` |
| `forbidden` | `.when(Condition)`, `.along(...)`, `.role(...)`, `.label("...")`, `.global()`, `.lemma()` |
| `invariant` | `.when(...)`, `.then(...)`, `.has(...)`, `.none(...)`, `.at_most(n, ...)`, `.at_least(n, ...)`, `.exactly(n, ...)`, `.along(...)`, `.role(...)`, `.label("...")`, `.global()`, `.lemma()` |
| `required` | `.label("...")`; `.along(...)`, `.role(...)` with [a total](#totals-sum-and-count) |
| `exclusive` | `.label("...")` |
| `holds` | `.has(...)`, `.none(...)`, `.at_most(n, ...)`, `.at_least(n, ...)`, `.exactly(n, ...)`, `.same(col, ...)`, `.below(col)`, `.above(col)`, `.along(...)`, `.role(...)` |
| `sets` | `.role(...)` on a copy, or on a line that writes [a row by its role](#rows-by-their-role-role); `.when(Condition)`, once, on a literal value |
| `after` | `.assert(...)`, `.label("...")` |
| `property` | `.along(...)`, `.role(...)`, `.global()`, `.fair(UseCase, ...)`; `.when(...)` directly after `unchanged(...)` |
| `exposes` | `.append()`, `.upsert()` (an entity), `.caller(actor \| system \| any)` (a use case) |
| `reads` | `.by(...)`, `.where(...)`, `.range(...)`, `.order(...)`, `.page(...)`, `.count()`, `.sum(...)`, each once |
| `index`, `unique` | `.where(...)`, once |
| `no_overlap` | `.by(...)`, `.where(...)`, each once |
| `links`, `relinks`, `unlinks` | `.role(...)` |
| `creates`, `updates`, `deletes` | `.apart()` on a use case's write: the row need not join the use case's other rows, so no `UnjoinedWrite`. `.many()` on a use case's `creates`: one call creates [several rows](#several-rows-in-one-call-many). `.each(Parent)` on a use case's `updates`, once: one call changes [every matching row](#every-matching-row-in-one-call-each) of a parent. `.role(role)` on a use case's `updates`: the row [the key of that role names](#rows-by-their-role-role) |
| `triggers` | `.counted(k)`, once, from an event to a use case; see [Counting raises](#counting-raises-counted) |
| every other predicate | none |

---

## Requirements and traceability

`achieves(Requirement, Goal)` ties a requirement to its outcome, `motivates(Requirement, Buc)`
to business value, `decides(Adr, ...)` a decision to what it shapes, and `applies_to` /
`constrains` scope quality objectives and guardrails.

### Goals and non-goals

<!-- derived-from #relationship-predicates -->

A `goal` holds a PRD's problem and how its outcome is measured: the description states the
problem, and `metric`, `baseline`, `target`, and `window` (all optional) the measure. `lint`
reports a goal with no `metric` or no `target` (`goal-unmeasured`) and a requirement that
achieves no goal (`requirement-no-goal`).

```rdra
goal ShortWait "受付から診察までの待ち時間を短くする"
  description "受付後に診察室へ案内されるまでの待ちが長いと、患者が帰ってしまう。"
  metric "受付から診察開始までの中央値"
  baseline "45分"
  target "30分"
  window "月次"

achieves(ReqSwiftCheckIn, ShortWait)
```

A non-goal is a `requirement` with `status "out-of-scope"` and a `rationale`. `lint` asks it for
no goal, and the requirement diagram draws it apart.

```rdra
requirement ReqNoOnlineConsultation "オンライン診療は対象外とする"
  status "out-of-scope"
  rationale "診察は来院して受ける前提で業務を分けているため、ビデオ通話による受付・診察・会計は扱わない。"
```

### Requirements

<!-- derived-from #relationship-predicates -->

```rdra
requirement ReqCheckout "Checkout must be reliable"
  description "The checkout flow must preserve customer intent."
  priority must
  source "Customer interview"
  stakeholder "Store Operations"
  owner "Product Owner"
  acceptance_criteria "A payment timeout leaves the cart recoverable."
  status proposed
  risk high
  rationale "Checkout failures directly block revenue."
```

`source`, `stakeholder`, and `acceptance_criteria` may repeat; other clauses keep the last
value. `acceptance criteria` and `acceptance` fail to parse with a message naming
`acceptance_criteria`.

### Architecture decision records

<!-- derived-from #relationship-predicates -->

An `adr` records which option was chosen, which were rejected, and why; a requirement says
what must be true.

```rdra
adr AdrCustomerOutbox "Publish customer changes through outbox"
  adr_status accepted
  context "External subscribers need customer changes."
  decision "Publish customer changes through a transactional outbox."
  consequence "Delivery becomes eventually consistent."
  accepted "Transactional outbox"
  rejected "Synchronous callback"
  reason "Avoid coupling write latency to external subscribers."

decides(AdrCustomerOutbox, CustomerSystem)
decides(AdrCustomerOutbox, Customer)
```

### Non-functional requirements

<!-- derived-from #relationship-predicates -->

`nfr` is a measurable quality objective, `quality` names the attribute, and `applies_to` scopes
the NFR. `constraint` is a guardrail rather than a metric, scoped with `constrains`.

```rdra
quality Performance "Performance"

nfr CheckoutLatency "Checkout latency"
  metric p95_latency_ms
  target "<=300"
  window "5m"
  slo "99.9%"
  availability multi_az
  resilience retryable

applies_to(CheckoutLatency, Checkout)
qualifies(CheckoutLatency, Performance)

constraint AuditRetention "Audit retention"
  audit enabled
  logging structured
  retention "7y"
  privacy restricted

constrains(AuditRetention, CoreSystem)
```

| Clause | Meaning |
|---|---|
| `metric` | Metric name (`p95_latency_ms`, `error_rate`). |
| `target` | Target value (`300`, `"<=300"`, `"<0.1%"`). |
| `window` | Measurement window (`"5m"`, `"30d"`). |
| `slo` | Service-level objective. |
| `availability` | Availability design (`multi_az`, `active_active`). |
| `resilience` | Fault tolerance (`retryable`, `degraded_mode`, `manual_recovery`). |
| `audit`, `logging` | Audit and logging markers. |
| `retention` | Retention period or policy. |
| `privacy` / `privacy_classification` | Privacy classification. |

---

## Business layer

A `business` is a coarse area of activity. A `buc` is one slice of business value in it,
placed with `belongs(Buc, Business)` and composed with `contains(Buc, UseCase)`. Flows and steps
order the work inside a BUC, and `triggers(Event, Buc)` hands work to the next BUC. See
[RDRA-ish Interpretation](./rdra-ish-interpretation.md).

### `belongs` context

```rdra
medium FrontDeskTerminal "Front Desk Terminal"
belongs(BucAppointmentScheduling, ClinicOps).by(FrontDeskTerminal).by("tablet")
```

`.by(...)` records the medium, device, or terminal: a string or a `medium` reference
(`.by(medium::...)`); a reference to another kind or an expression is `TypeMismatch`. Several `.by` clauses are alternatives. `.when(...)` was removed with
`timing`; a schedule is a [`timer`](#timers).

### Timers

```rdra
timer IntakeExpiryCheck "Nightly intake expiry check"
triggers(IntakeExpiryCheck, ExpireIntakeForms)
```

- A timer triggers a use case or a BUC, never an external system. Put its use case in a BUC
  like any other; one in no BUC (by `contains` or a covering step) is reported as an
  event-triggered one is.
- A timer is a free trigger: its use case runs whenever `now` and its guards allow, with no
  record of the timer firing. So is a use case a timer starts beside an event
  ([Triggers](./state-derivation.md#triggers)).
- A step may anchor it with `covers(Step, Timer)`.

#### A deadline that depends on a reason

<!-- constrained-by #a-value-that-follows-a-condition-when -->

A timer has no parameter: it is about the rows its use case binds, which a condition on that
use case or arm reads, `Date` columns compared with `now` included. So a deadline is a `Date`
column on the row; the timer's use case waits for `due_on <= now`; and the use case that
starts the period sets `due_on` from the reason, one guarded `sets` per reason
([A value that follows a condition](#a-value-that-follows-a-condition-when)):

```rdra
variation ExtensionReason "Extension reason" {
  disaster_area "Disaster area (60 days)"
  expert_inquiry "Expert inquiry (90 days)"
}
entity Claim "Claim" {
  id: Int @pk
  period: Enum(running, extended, overdue) @default(running)
}
entity Extension "Extension" {
  id: Int @pk
  reason: ExtensionReason
  due_on: Date
}
relate(Extension, Claim, 1:1)

creates(ExtendPeriod, Extension)
updates(ExtendPeriod, Claim)
transitions(ExtendPeriod, Claim.period, running -> extended)
condition DisasterArea "A disaster-area survey"
holds(DisasterArea, Extension.reason == disaster_area)
condition ExpertInquiry "An expert inquiry"
holds(ExpertInquiry, Extension.reason == expert_inquiry)
sets(ExtendPeriod, Extension.due_on == now + days(60)).when(DisasterArea)
sets(ExtendPeriod, Extension.due_on == now + days(90)).when(ExpertInquiry)

timer PaymentDeadline "Payment deadline"
triggers(PaymentDeadline, FlagOverdue)
updates(FlagOverdue, Claim)
condition DeadlinePassed "The extended deadline has come"
holds(DeadlinePassed, Extension.due_on <= now)
transitions(FlagOverdue, Claim.period, extended -> overdue).when(DeadlinePassed)

forbidden(Claim, Extension, Claim.period == overdue, Extension.due_on > now).along(Extension, Claim)
```

- Each `sets(..).when(..)` reads the reason the actor picked on the created row.
- `.when(DeadlinePassed)` reads the claim's extension through the `relate`. Without it the
  `forbidden` fails: the timer flags a claim before its deadline.
- The clock counts marks, not days. `now` starts at 0 and ticks to the top of the Int range
  (`0..5` by default), shared by every row. Here 60 days is 2 marks and 90 is 3
  ([Dates and lengths of time](#dates-and-lengths-of-time)). The checks say which deadline comes first and
  that nothing passes it early.

The older form also works: one timer per period, each use case guarded by the reason. It needs
no `Date` column, but no rule can say when the period ends.

### Business flows

```rdra
contains(BucCheckout, CheckoutFlow)
contains(CheckoutFlow, ReviewCart)
contains(CheckoutFlow, AuthorizePayment)
precedes(ReviewCart, AuthorizePayment)
excepts(AuthorizePayment, PaymentFailed)
repeats(PaymentFailed, ReviewCart)
covers(AuthorizePayment, CapturePayment)
covers(PaymentFailed, PaymentRejected)
```

A flow is optional. `precedes` is the main path, `branches` an alternative, `excepts` an
exception route, `repeats` a loop. A step is not the use case or event it covers: `covers`
anchors model elements to a business meaning, apart from `contains`.

### Event-triggered BUCs

<!-- constrained-by #relationship-predicates -->
<!-- derived-from ./rdra-ish-interpretation.md#business-flow -->

To describe a BUC that an event starts:

1. Declare the target BUC.
2. Write `triggers(Event, TargetBuc)`: the event starts that slice of value.
3. Once the entry action is known, add `contains(TargetBuc, EntryUseCase)` and, optionally,
   `triggers(Event, EntryUseCase)`. Both edges may stay.

```rdra
triggers(event::EncounterSigned, BucBillingClaims)
contains(BucBillingClaims, GenerateClaim)
triggers(event::EncounterSigned, GenerateClaim)
```

A use case a timer or event starts and that no `performs(Actor, UseCase)` names is the
system's work: the actors of its BUC do not perform it, and `check` asks no actor to hold its
permissions or those of its APIs. Once a `performs(Actor, UseCase)` names an actor, that actor
must hold them.

---

## Interaction layer

A use case is the concrete interaction: it displays screens, invokes APIs, touches entities,
and raises events. Most checks anchor here.

### Use case conditions

```rdra
usecase CapturePayment "Capture payment"
  precondition "The order is authorized."
  guard "Payment provider is available."
  postcondition "Payment is captured or a business error is raised."
  alternative "Customer chooses another payment method."
  error "Authorization expires before capture."
```

These clauses are review text, shown by `list --kind usecase` and not evaluated by `check`,
`states`, or `verify`. Each may repeat; `alternative_flow` spells `alternative`, and
`error_condition` and `business_error` spell `error`. For a checked postcondition write
`after(UseCase).assert(...)`; for a guard, a [condition](#conditions). `compensates(Refund,
Capture)` records a compensation.

### Screen fields and input/output mapping

```rdra
field ShippingAddress "Shipping address"
  access editable
  required true
  source actor

contains(CheckoutScreen, ShippingAddress)
maps_field(ShippingAddress, Order.shipping_address)
```

| Clause | Meaning |
|---|---|
| `access` | `editable` or `readonly` by convention; any token is accepted. |
| `required` | `true` or `false`. |
| `source` / `input` / `derived` | `actor` or `system` by convention; any token is accepted. |

`shows(Screen, Entity)` is the coarse link; `maps_field(Field, Entity.column)` maps one item to
one column, which must exist. `lint` `field-column-unwritten` warns on a field mapped to a
`@null` column that no `sets` and no `chooses` fills: add `chooses(UseCase, Entity.column)`
to the use case that records it, or `sets(UseCase, Entity.column == present)` where the value is
always given.

### Screen transitions

```rdra
navigates(CheckInScreen, EligibilityScreen).via(CheckInPatient)
```

`navigates(From, To)` says the user moves between the screens; `.via(UseCase)`, optional,
names the operation that causes it. A pair of screens may have one `navigates` per operation.
Both arguments must be screens. A `.via` that does not name exactly one use case, once, is
`NavigatesViaRequiresUseCase`. `diagram --kind screen` draws it, and, where none is declared,
the order a flow visits the screens ([Kinds](./cli-reference.md#kinds)). `diagram --kind
sequence` walks the `.via(UseCase)` edges of the use case it draws, screen by screen.

### `triggers` and event-driven BUC chaining

- `triggers(event::E, buc::B)` says the event starts a downstream BUC, when the entry use case
  is not fixed yet.
- `triggers(event::E, usecase::UC)` says the event runs a concrete use case. A triggered use
  case in no BUC is a warning.

**Order.** A use case an event triggers runs only after a use case that raises the event ran,
on the rows it ran on. The last step of each raiser records the event on its rows; the first
step of the triggered use case runs only on a row that carries the record: its own row of that
entity, its parent through the raiser's key, or an extra row joined to its own by the one key
between them ([Triggers](./state-derivation.md#triggers)). Below, `IssueCert` runs only after
`ExecuteCertIssue` raised `EvOrderExecuted` on the order, so `check` and `verify
--instance-count 2` pass:

```rdra
transitions(ExecuteCertIssue, CertificateOrder.status, requested -> executed)
raises(ExecuteCertIssue, EvOrderExecuted)
triggers(EvOrderExecuted, IssueCert)
creates(IssueCert, ClientCertificate)
relate(ClientCertificate, CertificateOrder, N:1)
after(IssueCert).assert(CertificateOrder.status == executed)
```

- The record is a latch: once raised on a row, the triggered use case runs there as often as
  its states and guards allow, and a second raise changes nothing (`.counted(k)` counts, see
  [Counting raises](#counting-raises-counted)).
- A use case several events trigger runs after any of them; `check` and `verify` judge it as
  one use case, and a trace names the copy that ran after `Ev` as `<UC>_by_<Ev>`.
- A raiser never waits for the use cases its event triggers.
- The infos `UnanchoredTrigger` and `UnjoinedTrigger` report how a trigger's rows tie to the
  raiser's; [Known verification gaps](./formal-verification.md#known-verification-gaps) names
  what the order leaves open.
- A guard that only restates the order is not needed. A guard that states what the handler
  needs (`holds(OrderExecuted, CertificateOrder.status == executed)` applied to `IssueCert`)
  stays true if the use case is later started another way.

`outbox(event::E)` marks an event published outside the model (an outbox, an external
subscriber). It silences only the warning for a raised event with no local `transitions` or
`triggers` consumer; an unraised event is still unraised.

#### A use case that also starts on its own

`triggers` has no opt-out: a use case a tracked event triggers runs only after that event,
whoever performs it. When it also starts without the event, model where: a second event,
raised by the use case that marks that point, with a second `triggers`. In
[insurance-claim-ops](../samples/insurance-claim-ops/README.md), `AssessDamage` follows either
settlement decision and also a survey report:

```rdra
raises(ReportSurvey, EvSurveyReported)
triggers(EvSurveyReported, AssessDamage)
```

Dropping the use-case edge (keeping `triggers(Ev, Buc)`) frees the use case, a model change a
reviewer sees.

#### Counting raises: `.counted`

<!-- derived-from ./design/counted-events.md#semantics -->

```rdra
raises(ReceivePayment, EvPaymentReceived)
triggers(EvPaymentReceived, PostToLedger).counted(2)
```

`triggers(Ev, UC).counted(k)` makes the edge count: each raise on a row adds one pending run,
each run of `UC` takes one, and `UC` runs only while one is pending. `k`, 1 to 16, is how many
may be pending per row. Use it for "once per event": every payment posted once, no
notification lost.

- A raise never waits. A raise that finds `k` pending is the violation
  `EventOverflow_<E>_<Ev>_<UC>` (`<E>` the entity it is raised on), reported with a trace and
  tried by the proof of `verify`. If `k` is the real capacity, it is a defect; if not, raise `k`.
  After an overflow the row keeps no count, and `UC` runs there as under the latch.
- Counting only removes runs, so it cannot make a passing `forbidden` fail. It exposes a run the
  latch allowed and the model never earned, through `leads_to`, `can_reach`, a deadlock, or a
  state with no witness: with `PostToLedger` fair, `leads_to(Payment.status == received,
  Payment.status == posted).fair(PostToLedger)` says every raise is handled.
- Each counted edge has its own count; handlers without `.counted` keep the latch. Each costs
  one value of `k + 2` per row in every cone that holds the raiser or the handler, and such a
  cone holds both. `codegen` prints no function for a use case that raises or handles one.

| Diagnostic | When |
|---|---|
| `UncountedTrigger` | The edge has no count to keep: the event is free, a timer or free event also starts the use case, the raisers share no entity, the use case raises the event itself, or a raiser binds the event's entity twice. The message names which. |
| `CountedTriggerInvalid` | `.counted` on a timer, BUC, or external system, a value outside 1 to 16, or a second `.counted` on one line. |

---

## System boundary

APIs are the operation boundary between a use case and the data it changes. Systems group
APIs, DTOs give them payloads, and permissions and media say who may reach them from where.

### External systems

```rdra
extsystem LabSystem "Laboratory System"
raises(LabSystem, EvLabResultReceived)               // inbound
triggers(EvLabResultReceived, ReceiveLabResult)
triggers(EvAppointmentScheduled, MessagingGateway)   // outbound: delivered to it
```

An external system talks to use cases only through events; there is no actor link. An event it
raises is a free trigger: the use case runs whenever its states and guards allow, as a timer's
does ([Triggers](./state-derivation.md#triggers)). An event delivered to it counts as consumed.
`lint` `rdra-extsystem-no-buc` names one no event in a BUC reaches.

### Publishing to other models

A model publishes what another model may reference; everything else stays internal.

```rdra
system AuthSystem "Authentication System"
api SessionApi "Session API"
contains(AuthSystem, SessionApi)
invokes(Login, SessionApi)
creates(SessionApi, Session)                  // Session is internal
transitions(Revoke, Session.status, active -> revoked)

// A projection of Session that auth writes and never reads.
entity SessionView "Session (published)" {
  session_id: Int @pk
  status: Enum(active, ended)
}
updates(SessionApi, SessionView)
sets(Login, SessionView.status == active)
updates(Revoke, SessionView)
sets(Revoke, SessionView.status == ended)

exposes(AuthSystem, Login)                    // callable on behalf of an actor
exposes(AuthSystem, SessionView).upsert()
```

- `exposes(System, UseCase)` publishes a use case. `.caller(actor)` (default) means another
  model calls it for a human actor, `.caller(system)` only a service identity, `.caller(any)`
  both. Under `system` or `any`, the use case is not reported for having no actor
  (`UseCasePermissionNoActor`, `ApiPermissionNoActor`).
- `exposes(System, Event)` publishes an event.
- `exposes(System, Entity).append()` or `.upsert()` publishes an entity: a projection the owner
  writes and never reads. `.append()` allows `creates` and `sets`; `.upsert()` also `updates`;
  `deletes` and `transitions` never.
- A published row is written in the transaction of the internal change it reports: a direct
  write joins the use case's one internal transaction whether or not a key links them (no
  `SeparateTxInferred`), so `Revoke` above is one action. A write through an API stays in that
  API's transaction, so route the internal change and the published write through one API.
- The owner's lifecycle (`states`, `check`, `export --kind tla`) skips published entities.
- `shares(System, Entity)` lets other models name an internal entity, at the cost of a
  `SharedInternalEntity` warning on every `check`; a second `shares` adds nothing.
- `list --kind surface` prints the published surface ([Surface text](./cli-reference.md#surface-text)).

| Diagnostic | When |
|---|---|
| `PublishedEntityMutated` | An `append` entity gets `updates`, or any published entity gets `deletes` or `transitions`. |
| `PublishedEntityReadByOwner` | The owner reads a published entity: `reads`, `shows`, `maps_field`, a `holds` body, `combines`, or a rule. |
| `PublishedEntityKeysInternal` | A `relate` joins a published entity and an internal one. |
| `PublishedNotInSourceTx` | A use case writes a published entity with no internal change, or with several internal transactions; or through an API that makes no internal change. |
| `InternalEntityExposed` | `exposes(System, Entity)` without `.append()` or `.upsert()`. |
| `PublishedEntityNeverWritten` (warning) | No use case writes the published entity. |
| `DuplicateExposure` | A second `exposes` of one element; the first stays. |
| `SharedEntityAlsoExposed` | `shares` on a published entity. |
| `ExposesChainInvalid` | A chain method on the wrong kind (`.append()` on a use case, `.caller` on an entity). |
| `ExposesCallerInvalid` | `.caller(...)` other than `actor`, `system`, `any`. |

### `api` and the API layer

```rdra
api OrderApi "Order API"
invokes(PlaceOrder, OrderApi)
creates(OrderApi, Order)
creates(OrderApi, OrderLine)
updates(PlaceOrder, Cart)          // a direct write is allowed too
```

**Actors.** A use case's actors are its direct `performs(Actor, UseCase)` actors and the actors
of every BUC that contains it. Each must hold the use case's and its APIs' permissions. So
`performs(Actor, Buc)` means the actor may run every use case of the BUC; an actor who runs only
some performs those use cases, or their steps (`performs(Actor, Step)` carries no permission).
`list --kind buc-roles` and the context diagram count all three forms. When a permission is
missing only because of `performs(Actor, Buc)`, the `ActorPermissionMissing` hint says so. A
use case with no actor needs one for its permissions (`UseCasePermissionNoActor`,
`ApiPermissionNoActor`), unless a timer or event starts it
([`triggers`](#triggers-and-event-driven-buc-chaining)) or another system calls it
(`exposes(..).caller(system)`).

**Transactions.**

- An invoked API's writes are one atomic group. Direct writes group by key connectivity over
  the whole `relate` graph (two written siblings of an unwritten parent group together); a
  write with no key link runs alone (`SeparateTxInferred` warning).
- An API invoked by several use cases is the same boundary in each. Split read-only and write
  APIs when they have different consistency contracts.
- `states` and `verify` run the groups (`UsecaseTx::groups()`) as steps, in order: the APIs in
  `invokes` order, then the key groups, then the isolated writes. One run is its steps in order
  on the rows the earlier steps bound, and other use cases may run between steps
  ([Runs of a split use case](./state-derivation.md#runs)). The first step carries the use
  case's `applies_to` guards; a guard applied to an API is on that API's step. An entity a use
  case only `sets` or transitions counts as updated.
- Two invoked APIs that write one entity work on one row: the later one goes on with the row the
  earlier one wrote, unless it creates the entity. A `sets`, `transitions` or `chooses` of the use case
  applies to the row once, in the first API that writes it. To move a row twice, or to change two
  rows of one entity in turn (take from one account, add to another), write one use case for each.

**System boundaries.**

- `contains(System, Api)` places an API in a system. A system's entities are those its APIs
  operate plus those it `owns`.
- `owns` keeps an entity in the boundary before every operation exists.
- A `relate` between entities of different systems warns unless a use case declares
  `coordinates(UseCase, A, B)`, which must invoke an API in each system that operates its
  entity.

**Parties.** A system that contains no API is a *party*. It declares which side owns which
entities, and nothing more: with no API it adds no transaction group and changes no step.

```rdra
system OpenIdProvider "OpenID Provider"
system RelyingParty "Microblog"
owns(OpenIdProvider, AccessToken)
owns(RelyingParty, AppSession)
relate(AccessToken, AppSession, 1:1)
```

- A party's `owns` does not warn `OwnedEntityWithoutApiOperation`.
- A `relate` with a party on either side does not warn `CrossSystemEntityRelation`. Parties
  share keys by design: the relation is the path one side's guards read the other's rows
  through.
- `coordinates` needs no API on a party's side (`CoordinationMissingApi`).
- A use case belongs to the party whose entities it writes. A use case that writes (creates,
  updates, deletes, `sets`, or transitions) entities of two parties warns
  `UseCaseWritesAcrossParties`, unless it `coordinates` an entity of each. Reads, guards
  included, may cross parties freely.
- A system gains its first `contains(System, Api)` and stops being a party: the API
  warnings above apply to it again.

| Diagnostic (warning) | When |
|---|---|
| `ApiNeverInvoked` | No use case invokes the API. |
| `ApiInvokedButNoEntity` | An invoked API operates no entity. |
| `ApiInMultipleSystems` | An API is in several systems. |
| `EntityInMultipleSystems` | APIs of several systems operate the entity. |
| `EntityOwnedByMultipleSystems` | Several `owns` of one entity. |
| `OwnedEntityWithoutApiOperation` | A system with APIs owns an entity none of them operates yet. |
| `ApiOperatesEntityOutsideOwner` | An API operates an entity another system owns. |
| `CrossSystemEntityRelation` | A `relate` crosses the entity sets of two systems with APIs. |
| `CoordinationNotCrossSystem` | `coordinates` names a pair that does not cross two systems. |
| `CoordinationMissingApi` | The coordinating use case invokes no API on one side. |
| `UseCaseWritesAcrossParties` | A use case writes entities of two parties and `coordinates` no pair of them. |

### API contracts

<!-- derived-from #relationship-predicates -->

```rdra
api CreateOrder "Create order"
  method POST
  path "/orders"
  idempotency "idempotent"
  mode sync
  auth bearer

dto CreateOrderRequest "Create order request" {
  customer_id: Int
  note: String @null
}
request(CreateOrder, CreateOrderRequest)
response(CreateOrder, OrderResponse)
error_response(CreateOrder, ErrorResponse)
```

| Clause | Meaning |
|---|---|
| `method` | HTTP method (`GET`, `POST`, `PUT`, `DELETE`). |
| `path` | HTTP path, a string. |
| `idempotency` | `idempotent`, `non_idempotent`, or any token. |
| `mode` | `sync`, `async`, or any token. |
| `auth` / `auth_scheme` | `bearer`, `oauth2`, `api_key`, or any token. |

A DTO body has the column form of an entity body; `@null` makes a field optional. A `@check` compares
fields of the one DTO (`last_on: Date @check(last_on >= first_on)`). It is no rule of the lifecycle, so
`check` and `verify` do not test it: the [generated readers](./codegen.md#the-dtos-of-an-api) refuse a value that
breaks it, and the OpenAPI and JSON Schema exports write its text. One that reads `now`, compares a `Date` with a `DateTime`, or
compares a field with itself is left out of the readers, with the warning `DtoCheckNotRead`. An API with
only one of `method` and `path` is `lint` `api-contract-incomplete`, with neither
`api-contract-missing`. [`export`](./cli-reference.md#export) says how `openapi`, `asyncapi`, and
`json-schema` project these; event protocols, servers, and payload schemas are not modeled.

A DTO field can hold a list of another DTO, such as the lines of an order:

```rdra
dto OrderLineRequest "Order line" {
  product_id: Int
  qty: Int @range(1..99)
}
dto CreateOrderRequest "Create order request" {
  note: String(200) @null
  lines: List(OrderLineRequest, 1..50)
}
```

`List(D)` holds any number, `List(D, 50)` at most 50, and `List(D, 1..*)` at least one. It takes `@null` and
`@label` alone: a condition goes on a field of the inner DTO. A list of a DTO that names none or that would hold itself, or of a size with no
value, is `InvalidDtoList`. A list is of a DTO, and stands in a DTO: a list of numbers is a DTO of one field, and an
entity has a `relate` instead. The readers and the exports write a DTO's lists after its other fields.

#### Mapping DTO fields to columns

```rdra
maps_field(OrderResponse.order_id, Order.id)
maps_field(OrderResponse.customer_id, Order.customer_id)
```

A DTO field maps to one column, which may be a generated key column. A second `maps_field` for
it is `DuplicateFieldMapping`; a field or column that does not exist is `UnknownColumn`. Types
are not compared. With an API in place of the DTO, `maps_field(ViewOrderApi.order_id, Order.id)` maps the
`{order_id}` of the API's path: `export --kind openapi` gives the parameter the type of the column, and the
[generated readers](./codegen.md#the-dtos-of-an-api) take it as an `OrderId`. A name that is not in the path, that is mapped
already, or a `Bool` column is `InvalidPathMapping`; a segment whose name is no identifier, `{order-id}`, stays text. `export --kind json-schema` marks the field `x-rdra-ish-maps-to: "Order.id"`.
A read by an API with a [query shape](#query-shapes) selects the columns its `response` fields
map, in field order, each under its field name (`SELECT "id" AS "order_id", "customer_id" FROM
"Order" ...`); a read by a use case, or one whose response maps no column, selects every column.

### Access constraints

```rdra
permission ScheduleWrite "Schedule Write"
medium StaffTerminal "Staff Terminal"
has_permission(Staff, ScheduleWrite)
requires_permission(BookAppointment, ScheduleWrite)
requires_medium(BookAppointment, StaffTerminal)
requires_permission(BookingApi, ScheduleWrite)
```

- `check` compares `requires_permission` with `has_permission` on every actor that can perform
  the use case, and an API's per invoking use case, so a shared API must be authorized on every
  path (`ActorPermissionMissing`; `--strict` makes these errors).
- A screen inherits the constraints of each use case that displays it and of each API that use
  case invokes; `csv --kind screen-constraints` lists those paths.
- `csv` / `list --kind actor-permission-audit` shows `missing` (required, not assigned) and
  `excess` (assigned, required by no performer path).

---

## Data layer

`entity` is the logical data model: its body declares columns, and `relate` declares
relationships and generates keys. Inline `Enum`, `Bool`, and `@null` columns are the state axes
the lifecycle reasons about. A column whose value an actor chooses is typed by a
[`variation`](#variations); it is an axis only when a `sets`, a rule, a condition body, an
`after` assertion, or a `property` names it.

### Entity bodies

```rdra
entity Order "Order"
  table "orders"
  rows 5000 {
  id: Int @pk
  total: Money
  delivered_at: DateTime @null
  status: Enum(pending, paid, shipped, delivered, cancelled) @default(pending)
}
```

- Each column is `name: Type [annotations...]`. A DTO body has the same form, its fields
  payload fields.
- `table "name"` names the table in `export --kind sql` and `dbml`, with its keys and indexes.
  Every other output and every rule name keeps the entity id.
- `rows <n>` estimates the table size: `lint` `query-index-missing` skips an entity under
  10,000 rows, and a `.has` / `.none` over 1,000,000 or more wants an index of its own (see
  [Query shapes](#query-shapes)). Bare (`rows 5000`) or quoted, where `_`, `,`, and an exponent
  are allowed (`rows "1_000_000"`, `rows "5e7"`). A value that is not a whole number is
  `InvalidRowEstimate`.

#### One row per parent: `@per`

`@per(Parent)` before the body says that each `Parent` row has exactly one row of the entity
from the start, joined 1:1, which has not been issued yet. Use cases leave that state by a
`transitions` arm, not by `creates`: a token that is issued, refreshed and revoked again and
again keeps one row per grant.

```rdra
entity AccessToken "Access token" @per(Grant) {
  id: Int @pk
  status: Enum(valid "Valid", expired "Expired", revoked "Revoked") @index
}
transitions(RedeemCode, AccessToken.status, (none, valid, expired, revoked) -> valid)
```

It is sugar for the explicit encoding, which builds the same system
([semantics.md, "Entities per parent"](./theory/semantics.md#per)):

```rdra
entity AccessToken "Access token" {
  id: Int @pk
  status: Enum(none "Not issued", valid "Valid", expired "Expired", revoked "Revoked") @default(none) @index
}
relate(AccessToken, Grant, 1:1)
```

- `status` gets the value `none "Not issued"` first and `@default(none)`. An entity that
  declares no `status` gets `status: Enum(none "Not issued", issued "Issued") @default(none)`.
- The entity is pre-existing, so every slot starts present, at `none`, under the parent slot of
  its own index (D4, Identity). Give it as many slots as its parent when an
  `--instance-count` override changes one of them.
- `@per` nests (`entity RefreshFamily @per(AccessToken)`) and siblings share a parent.
- Errors: `creates`, `deletes`, `links`, `relinks` or `unlinks` of the entity
  (`PerEntityWritten`); a write of it (`updates`, or the update `transitions`, `sets`,
  `chooses`, `drives` or an invoked API's `updates` implies) beside `creates` of one of its
  parents in one use case, in the step of the create or a step before it, which would move the
  row to the created parent (`PerEntityMoved`); another `relate` between
  the entity and the parent (`PerRelateRepeated`); a `status` that is no Enum, lists `none`, or
  has `@default` or `@null` (`PerStatusColumn`); `@per` of the entity itself (`PerOfItself`) or
  a chain of `@per` that closes (`PerCycle`); `@per` on another kind (a parse error). A parent
  that names no entity is `undefined symbol`.

#### Column types

| Type | Meaning |
|---|---|
| `Int` | Integer. |
| `String`, `String(n)`, `String(m..n)` | Text, at most `n` characters, and at least `m`: `String(1..50)` is not empty, and `String(1..*)` has no longest. |
| `Money`, `Money(p, s)` | Amount, `p` digits, `s` after the point (`Money(12)` is `Money(12, 0)`). |
| `Decimal`, `Decimal(p, s)` | Decimal number. |
| `DateTime`, `DateTime(tz)`, `DateTime(local)` | Date and time, with or without the zone. |
| `Date` | Date. |
| `Bool` | Boolean; a state axis. |
| `Enum(a, b, c)` | Inline value set; a state axis, and a state model when `transitions` drive it. A value may carry a label: `Enum(pending "受付前", paid "支払済")`, which diagrams and the `states` table show. `lint` `enum-attribute` warns on one nothing moves. |
| `List(<DtoId>)`, `List(<DtoId>, 1..50)` | In a DTO alone: a [list of another DTO](#api-contracts). |
| `<VariationId>` | A [variation](#variations): one of its values. An attribute, never a state axis or lifecycle. An id that names no variation is `UnknownColumnType`. |

Type arguments are for the schema: `export --kind sql`, `dbml`, and `json-schema` print them.
`check`, `states`, and `verify` ignore them: an `Int` or `Decimal` in a rule ranges over
`0..--int-range-max`. Arguments on another type, a length or precision that is not positive, a
scale above the precision, a longest length below the shortest, or a `DateTime` argument other than `tz` / `local` is
`InvalidTypeArgs`.

#### Column annotations

| Annotation | Meaning |
|---|---|
| `@pk`, `@pk(a, b)` | The primary key, or a composite one over the named columns. A `relate` generates one key column per key column. On an entity some use case creates, the lifecycle checks one over foreign key, Enum, Bool, or variation columns, and numbers or dates each creating use case sets to a literal, as `Unique_<Entity>_<columns>`; any other is left to the database ([Unique column sets](./state-derivation.md#unique-column-sets)). |
| `@unique`, `@unique(a, b)` | A unique constraint, single or composite. The lifecycle checks it as `Unique_<Entity>_<columns>` when it holds every column's value; a key column such as `room_id` reads as its key's owner. A set with a column the lifecycle holds no value of (a `String`) is left to the database. On an entity with a `@soft_delete` column it holds among live rows ([Unique column sets](./state-derivation.md#unique-column-sets)). Two rows whose column is null do not agree. |
| `@index`, `@index(a, b)` | An index, single or composite. One with a sort direction or over some rows is an [`index(...)`](#indexes-over-some-rows-index-unique) statement. |
| `@check(expr)` | A check over the entity's own columns (`and`, `or`, `not` over comparisons), typed like a `forbidden` comparison. A missing column is `UnknownColumn`; arithmetic is `ArithNotInCheck`. Checked as `Check_<Entity>_<column>_<n>` ([Checks](./state-derivation.md#checks)). |
| `@range(a..b)` | The numbers an `Int`, `Money` or `Decimal` holds, both ends included, with `*` for an open end: `@range(1..100)`, `@range(0.01..*)`, `@range(-5..5)` ([Value conditions](#value-conditions)). |
| `@format(email)`, `@format(uuid)`, `@format(guid)`, `@format(ulid)`, `@format(base64)` | What the text of a `String` spells ([Text formats](#text-formats)). |
| `@null` | Nullable: `null` is one of the column's values. A nullable `Int`, `String`, ... is an axis `{null, present}`; a nullable `Enum`, `Bool` or variation column holds `null` beside its values (see [Null](#null)). |
| `@default(v)` | The start value. On an `Enum`, one of its values (else `InvalidEnumVariant`); on a `Bool`, `true` or `false` (else `InvalidBoolValue`); on a variation column, one of its values (else `InvalidVariationValue`); `@default(null)` is none of these. An integer default on a numeric or date column a rule reads lies in `0..2147483647` (else `IntLiteralOutOfBounds_<Entity>_<value>`). A variation column starts at any value unless the creating use case sets it; its `@default` does not pick the start (info `DefaultOnVariationIgnored`, see [Actions](./state-derivation.md#actions)). |
| `@default(now())`, `@default(uuid())` | A database-computed default: the current date or time on a `Date` / `DateTime`, a random UUID on a `String`. The lifecycle reads such a `@null` column as present at creation, and a date a rule reads as the time of the creation. Another type is `InvalidColumnFunction`. |
| `@on_update(now())` | Each update writes the current date or time (`Date` / `DateTime`); the SQL export leaves it to a trigger or the application. |
| `@generated(identity \| uuid \| ulid)` | How a key is made: `identity` (an `Int` the database numbers), `uuid` (a `String` with a random UUID), `ulid` (a `String` the application fills). A key column copies its parent column's type. `verify` takes a set with such a column as unique, unless a use case sets the column ([Unique column sets](./state-derivation.md#unique-column-sets)). A wrong type or value is `InvalidColumnFunction`. |
| `@version` | An `Int` that counts the updates of a row, as `sets(UC, E.version == E.version + 1)` in every use case that updates it: 1 on a new row, or its `@default`. A use case that writes the column with a line of its own adds nothing. A condition refuses an update made from an older version: `holds(Fresh, E.version == given(E.version))` ([The value a caller gives](#the-value-a-caller-gives-given)). The lifecycle holds the column only where a rule reads it. Another type is `InvalidColumnFunction`; a second `@version`, or one on a `@derived` column, is an error. |
| `@label("...")` | The column's display label. |
| `@soft_delete` | The soft-delete marker (`deleted_at`, `is_deleted`). `deletes` sets it in place of removing the row, unless a use case writes it ([Deleting a parent](#deleting-a-parent)). |
| `@history` | Part of history or versioning (`valid_from`, `version`). |
| `@tenant` | The tenant discriminator. A key unique within a tenant is a composite set with it: `code: String @unique(tenant_id, code)`. |
| `@personal`, `@secret` | The column holds personal data, or a credential such as a password hash. Outputs name the mark, and `check` follows the value ([Personal data and secrets](#personal-data-and-secrets)). |
| `@end(v, ...)` | States of an `Enum` or variation column a row may stay at for good: no `Deadlock` there, even when an arm leaves it, and the state diagram draws an end state. An undeclared value is `UnknownEndValue`; `@end` on a column with no values is `EndOnNonEnumColumn`. `lint` `end-redundant` warns on a value no arm leaves ([Deadlocks](./state-derivation.md#deadlocks)). |
| `@derived(expr)` | Derived from the entity's own columns: a condition for a `Bool` (`@derived(qty >= 3)`), or one `+`, `-`, or `*` over a column or integer for an `Int`, `Money`, or `Decimal` (`@derived(total - discount)`), or another date column `+` or `-` a length of time for a `Date` or `DateTime` (`@derived(delivered_at + days(30))`, [Derived dates](#derived-dates)). A non-numeric operand is `ArithTypeMismatch`; an expression that cannot give the column's type is `DerivedTypeMismatch`. It takes no `@check`, `@default`, `@pk`, or `@unique` (`DerivedColumnAnnotation`); a `sets` on it is `DerivedColumnWritten`. It may read another derived column of the entity, but not in a cycle: columns that read each other, or one that reads itself, are `DerivedColumnCycle`, which names them in order from the first one declared. A logical one that reads a derived column may hold at most 64 comparisons once every derived column it reads is substituted, each substituted comparison counted as well (`DerivedChainTooLarge`). A derived column counts once in a comparison that the lifecycle reads through its expression at most once (`d == true`, `d != false`, `d == false`), and twice in one it reads twice (`d == null`, `d == present`, `d in (true, false)`), so a chain of `d == null` links doubles per link and the limit admits six. Rules, conditions and properties read either kind ([Derived numbers](#derived-numbers)). |

- A composite `@pk(...)`, `@unique(...)`, or `@index(...)` is written on one column line but
  belongs to the entity.
- `@check(...)` and `@derived(...)` take an unquoted expression. The quoted form
  (`@check("qty >= 1")`) is a parse error whose message gives the rewrite. A comparison there
  reads its right-hand side as every comparison does ([Bare identifiers](#bare-identifiers)):
  `@check(status == open or closed_at == present)`.
- `fmt` keeps a written `Order.qty` qualifier; the exports print bare column names.
  [`export`](./cli-reference.md#export) says how DBML, SQL, and JSON Schema print each
  annotation and key.

#### Derived numbers

`forbidden`, `invariant`, `holds` and the other rules, conditions and properties compare an
arithmetic `@derived` column as they compare a stored number:

```rdra
entity Order "Order" {
  id: Int @pk
  qty: Int
  price: Int
  discount: Int @null
  amount: Int @derived(qty * price)
  net: Int @null @derived(amount - discount)
}
entity Customer "Customer" { id: Int @pk  limit: Int }
relate(Order, Customer, N:1)
usecase Approve "Approve"
condition Within "Within the limit"
holds(Within, Order.amount <= Customer.limit)
applies_to(Within, Approve)
forbidden(Order, net < 0)
```

- The value is the one the expression gives in each state. It is not cut to the Int range of the
  run: with `--int-range-max 5`, `amount` goes up to 25 and `net` down to -5. A literal past every
  value the column can take, such as `amount > 26` there, is `IntLiteralOutOfBounds`.
- It is null while an operand is, and compares as any null does ([Null](#null)).
- `Money` and `Decimal` columns are compared as whole numbers, as stored ones are.
- The run tracks every column the expression reads, so a rule on a product of two columns a caller
  chooses can take many more states than one on a stored number.
- An expression that reads a key is `DerivedColumnRead`: the lifecycle holds which row a key names and
  not its number. So is one whose value can pass 2147483647, the largest number TLC holds, as the
  fourth power of a column can at a wide Int range, and one with more than 64 operations once the
  derived columns it reads are put in.
- `unchanged(amount)` and a `sets` that writes the column are errors. Write them on the columns it is
  derived from.
- The generated function reads the column from the row it is given. On a row it creates or changes, it
  calculates the number once and uses it for the condition, the copy and the row.

A `sets` reads the number too: a copy keeps it in a column that stays when its columns change, and an
addition moves a total by it:

```rdra
creates(PlaceOrder, OrderLine)
chooses(PlaceOrder, OrderLine.qty)
sets(PlaceOrder, OrderLine.charged == OrderLine.amount)                    // qty * price as it is now
sets(PlaceOrder, Account.balance == Account.balance - OrderLine.amount)
```

- The use case does not run where the column written cannot hold the result: a number past the Int range
  of the run, below 0, or outside the column's `@range`. With `--int-range-max 5` no order of 2 times 3
  is placed above, so raise the range to see one ([The range](#adding-to-a-column)).
- A row the use case creates gives the number of the values it is created with. An existing row gives the
  one it had before the step, also where the same step writes a column the expression reads.
- A copy is null while an operand of the expression is, so its target takes `@null` then. An addition
  takes no number that can be null.

#### Derived dates

A `Date` or `DateTime` can follow another column of its type by a length of time:

```rdra
entity Order "Order" {
  id: Int @pk
  delivered_at: DateTime @null
  return_by: DateTime @null @derived(delivered_at + days(30))
}
condition InTime "The order can still be returned"
holds(InTime, Order.return_by >= now)
```

- It takes `+` or `-` and one `days(n)`, `hours(n)` or `minutes(n)`, as a `sets` does
  ([Dates and lengths of time](#dates-and-lengths-of-time)); a `Date` takes `days`. The column on the left can be
  another derived date. Anything else is `DerivedDateUnsupported`, and `now` is no column of the row.
- Rules, conditions, properties and `sets` read it as any date. It is null while the column it moves is.
- `check` and `verify` give the length its marks of the clock, with those of the `sets` lines. The value is
  the true one, also before the first mark or past the last.
- PostgreSQL computes it as a stored generated column, in UTC, so `days(1)` on a `DateTime` is 24 hours. So does
  SQLite for a `Date`. SQLite's own functions drop the offset and the finer digits of a `DateTime`, so there the column is an ordinary one,
  which the generated function writes. Code of your own that writes such a table has to write it too.

#### Value conditions

`@range(1..100)`, the lengths of `String(1..50)` and a `@format` such as `@format(email)` say which values a column of an entity or a field
of a DTO holds. They are about a value, so a null breaks none:

```rdra
entity OrderLine "Order line" {
  id: Int @pk
  quantity: Int @range(1..100)
  price: Decimal(8, 2) @range(0.01..*)
  memo: String(1..200) @null
  receipt_to: String(254) @format(email)
}
```

- The [generated DTO readers](./codegen.md#the-dtos-of-an-api) refuse a value outside, the SQL export
  writes a `CHECK`, and the OpenAPI and JSON Schema exports write `minimum`, `maximum`, `minLength`,
  `maxLength`, and a `format` or a `pattern`.
- A length counts characters (Unicode code points). A space is one, so `String(1..50)` takes `" "`.
- **A DTO field takes the condition of its column.** With `maps_field(AddLineRequest.quantity,
  OrderLine.quantity)` the readers hold the field to `@range(1..100)`, and to its own condition as
  well. A bound of its own that lies outside the column's has no effect, which is the warning
  `DtoConditionWider`; two that no value meets are the error `DtoConditionUnmeetable`. A field of
  another type than the column does not take its condition (`DtoConditionNotInherited`). `Money`
  and `Decimal` are one type here.
- A `@check` compares columns, and a null meets none of its comparisons but `!=`; it stays with the
  entity or the DTO it is written on.
- A range that holds no number of the column's type, has no bound, or has a fraction on an `Int` is
  an error, and so is a `@format` on a `String` with no room for it, such as `@format(email)` on a
  `String(2)`. So is a first value outside the column's own condition: a `@default`, the 1 of a
  `@version`, the 36 characters of a `uuid`, the 26 of a `ulid`. `@generated(uuid)` meets
  `@format(uuid)` and `@format(guid)`, `@generated(ulid)` meets `@format(ulid)`, and neither meets
  another.
- **New ids start in the range.** The generated stores and `@generated(identity)` number the rows of
  `id: Int @pk @range(100..*)` from 100, and the text ids of `String(4..8)` from `0001`. SQLite's own
  numbering of an `INTEGER` key does not read the range. A key with a `@format` of an id gets
  [one of its own](#text-formats).
- A database can take a value that the readers refuse. SQLite compares numbers as floating point, so
  a digit past the 15th can pass; PostgreSQL cuts spaces at the end of a text that is too long, and
  takes `NaN` above a lower bound.
- **`check`, `states` and `verify` keep a number column in its range.** A step that would leave it
  outside does not run: a sum, a copy, or a number the caller chooses. A `sets` of a number outside
  is the error `ValueOutsideRange`, a `sets` that copies between two columns whose ranges, lengths or
  formats no value meets together is `CopyOutsideCondition`, and a use case that creates a row and gives the column no value,
  where 0 is outside, is `StartOutsideRange`. The numbers explored are still `0..5`
  (`--int-range-max`): a range with none of them, with numbers below 0, or with a fraction as a
  bound among them (`0.01..*` is explored from 1) draws the warning `RangeNotExplored`, and a column no rule or step reads as a number is not explored, as without a
  range. A length and a format are not read.
- **The generated domain functions refuse a value outside**, with `Rejected` and the condition
  `Range_<Entity>_<column>`, `Length_<Entity>_<column>` or `Format_<Entity>_<column>` ([Code
  generation](./codegen.md#transition-functions-dispatchers-and-contracts)). The generated tests give
  them values inside, and one value past each end.

#### Text formats

<!-- constrained-by #value-conditions -->

`@format(..)` says what the text of a `String` spells. It is a [value condition](#value-conditions), on a column of an
entity or a field of a DTO:

```rdra
entity Post "Post" {
  id: String(26) @pk @format(ulid)
  request_id: String @format(uuid) @unique
  contact: String(254) @format(email)
  thumbnail: String(20000) @format(base64)
}
```

| Format | Takes | Refuses |
|---|---|---|
| `email` | what a browser takes in `<input type="email">`: `ann@example.com`, `ann@localhost` | `Ann <ann@example.com>`, a quoted part before the `@`, a letter past ASCII |
| `uuid` | a UUID of RFC 9562: a version from 1 to 8 with the variant of the RFC, and the nil and the max UUID | another version or variant, braces, a text without its hyphens |
| `guid` | 32 hex digits grouped as a UUID groups them, whatever the version and the variant. Every `uuid` is a `guid` | braces, a text without its hyphens |
| `ulid` | 26 digits of Crockford's base 32, the first one up to `7`: 128 bits | `I`, `L`, `O` and `U`, which that base leaves out |
| `base64` | base64 of RFC 4648, section 4, with its padding, and the empty text | the URL-safe `-` and `_`, a text without its padding, a line break, a bit set past the last byte (`Zh==`) |

- **One pass over the text.** The generated readers and functions check a format without a parser or a library. They take
  time that grows with the length alone, whatever the text.
- **Case.** A `uuid`, a `guid` and a `ulid` take capital and small letters, as their standards ask of a reader. A key and a
  `@unique` compare the text, so `0190C2E5-..` and `0190c2e5-..` are two keys. Change the case where the value comes in if
  callers send both.
- **Lengths** count the characters of the text: `String(20000) @format(base64)` holds 15,000 bytes. An email address has
  no longest length, so give the column one, `String(254)`.
- **New ids.** The generated stores give a new row an id of the key's format, one at a time or for each row of a `.many()`:
  a random UUID (version 4) for `uuid` and `guid`, and for `ulid` the time in milliseconds and 80 random bits. ULIDs made in
  one millisecond are in no order. The database makes them, so servers whose clocks differ agree on the time.
  `@generated(uuid)` and `@generated(ulid)` on the key say the same without the condition on the text. A store in memory
  numbers the rows in the format instead (`00000001-0000-4000-8000-000000000000`), so that a test runs alike each time. The
  caller gives a key that is an `email` or `base64`, and any key that a use case `chooses`.
- **Two formats that meet.** A DTO field mapped to a column has to have one text in both formats. `uuid` and `guid` do, and
  the field is a `uuid`; any other two are the error `DtoConditionUnmeetable`.
- **Exports.** PostgreSQL holds the column with a `CHECK` on a regular expression. SQLite has none, so its schema lists the
  condition as not enforced. `openapi` and `json-schema` write `format` for `email` and `uuid`, and a `pattern` for the
  others, which have no format there.

#### Personal data and secrets

```rdra
entity PersonalInfo "Personal information" {
  id: Int @pk
  given_name: String @label("Given name") @personal
  birth_date: Date @null @personal
}
entity PasswordCredential "Password credential" {
  id: Int @pk
  password_hash: String @secret
}
```

`@personal` marks data about a person, `@secret` a credential: a password hash, a salt, a
token. An entity or DTO column takes either one. A mark records the author's judgement; it does
not decide what a law counts as personal data. The two behave alike, and are apart so that a
list of the personal data holds no credentials: `list --kind entity --format csv` and
`csv --kind entity` have a `sensitivity` column with `personal`, `secret`, or nothing. The JSON
Schema and OpenAPI exports write `x-rdra-ish-sensitivity`, and SQL and DBML a note. `codegen`
wraps the values in a type that logs do not print ([Personal data and
secrets](./codegen.md#personal-data-and-secrets)). The diagrams, `states`, and `verify` do not
read a mark.

A key column a `relate` generates or adopts has the mark of the parent column it refers to
(`.references(email)`).

| Diagnostic | When |
|---|---|
| `SensitivityConflict` | One column has both marks. |
| `SensitiveKeyColumn` | The marked column is part of the primary key, or a `relate`'s key to an unmarked column. |
| `SensitiveStateColumn` | `transitions` moves the marked column: a state's name is in diagrams, findings, and types. |
| `SensitiveValueUnmarked` (warning) | A marked value reaches an unmarked column: a `sets` copy, a `@derived` that reads it, or a DTO field `maps_field` maps to it. A test for `null` or `present` reads no value: a mark does not hide whether the column holds one. |

`check` cannot tell that a mark is missing on a column of its own.

### Variations

```rdra
variation PaymentMethod "Payment Method" {
  cash "Cash"
  card "Card"
  adjustment            // the label is optional
}

entity PaymentTransaction "Payment Transaction" {
  id: Int @pk
  method: PaymentMethod @default(card)
}
```

A variation lists the values an actor chooses from: at least one, each an identifier with an
optional label, unique within the variation. RDRA keeps them apart from the state model: a
payment method is picked, an order status is driven. A value, an `Enum` variant, or a column
may be named with a kind keyword (`field`, `screen`, `goal`, ...), and is written so wherever a
column or a value is expected (`Campaign.goal`, `.by(goal)`, `draft -> field`). Any entity or DTO column may
take the variation as its type; `@default` and `sets` values are checked against its values
(`InvalidVariationValue`). The type name resolves through the file's imports, like a reference.

| Output | Inline `Enum` column | Variation-typed column |
|---|---|---|
| `states` | One axis; unreached variants reported | No axis, no reachability check |
| `transitions` | Allowed | `TransitionsColumnNotEnum`: an attribute has no lifecycle |
| TLA+ export | A lifecycle column per column `transitions` names | An axis only when a `sets`, a rule, an `after` assertion, or a `property` names it; `Init` chooses freely among every value |
| an update | A `transitions` arm or `sets` moves it | Keeps its value unless the use case `chooses` it |
| `export --kind dbml` | One `Enum <Entity>_<column>` per column | One `Enum <VariationId>` shared |
| `export --kind json-schema`, `openapi` | `enum` of the variants | `enum` of the values |
| ER diagram, `csv` / `list --kind entity` | Type `Enum` | Type is the variation id |

#### Several rows in one call: `.many()`

A `creates` is one row per call. `.many()` after it says the caller gives a list, one row or more:

```rdra
relate(OrderLine, Order, N:1)
creates(PlaceOrder, Order)
creates(PlaceOrder, OrderLine).many()
chooses(PlaceOrder, OrderLine.quantity)
```

- The checks also reach every state in which one call created further rows, up to
  `--instance-count` rows ([Calls of several
  rows](./state-derivation.md#several-rows)). At one row per entity there is no second line, so
  check such a rule at two or more.
- In the generated service layer, `executePlaceOrder` takes the lines as a list and stores them
  all in one transaction ([The skeletons](./cli-reference.md#the-skeletons)).
- The use case creates the parent of the rows too (`Order` here), in the same transaction, with
  an N:1 key between them. Otherwise it is the error `UnsupportedMany`, which gives the reason.
- A row the use case updates and each line has a key to is one per line. With `relate(OrderLine,
  Product, N:1)`, `updates(PlaceOrder, Product)` updates the product of each line, and
  `sets(PlaceOrder, Product.stock == Product.stock - OrderLine.quantity)` takes the line's quantity
  from it ([Adding to a column](#adding-to-a-column)). Two lines of one product both take from it,
  and a line the stock does not cover refuses the whole call. An order that is cancelled gives its
  stock back in a use case of its own, one line per call
  (`samples/formal-verification/order_stock.rdra`).
- A condition that reads a row of the line is asked for every line, over a join too:
  `holds(ActiveAccount, Account.active == true).along(Line, Balance, Account)` refuses a call with one line on a closed
  account, wherever it is in the list. A condition that reads no row of the line, such as one on the order's
  customer, is asked once, before the call writes. One on each line that also looks through the rows of the
  parent's entity is the error `UnsupportedMany`.
- A value of each line can be added to a column of the parent, which starts at its `@default`:
  `sets(PlaceOrder, Order.total == Order.total + OrderLine.amount)`. The order the call returns and
  stores holds the sum of all its lines. The value may be on another parent of the line, such as
  `Product.price`; one of the order itself or of its customer is added once per call. A condition can limit that total from above, as in
  `holds(WithinCredit, Order.total <= Customer.credit)`: the line that passes the limit refuses the
  whole call. A condition that only the last line can meet, such as `Order.total >= 100`, is the error
  `UnsupportedMany`: check it in the use case that comes next. For a column that the lines take from
  (`- OrderLine.amount`) it is the lower limit that can be checked.
- Rows of one list differ on a `@unique` set, or a primary key, that names the parent and a value
  the caller gives: `@unique(order_id, product_id)` makes the call refuse two lines of one
  product.
  A set the checks take as unique, such as one with a number `chooses` gives, is left to the
  store: its unique constraint refuses the second row, and the whole call rolls back.
- `.many()` takes no argument: with one it is `ManyRequiresNoArguments`.

#### Every matching row in one call: `.each`

An `updates` changes one row per call. `.each(Parent)` after it says the call changes every row of the entity
that belongs to the parent's row:

```rdra
relate(OrderLine, Order, N:1)
transitions(CancelOrder, Order.status, open -> cancelled)
transitions(CancelOrder, OrderLine.status, held -> released)
updates(CancelOrder, OrderLine).each(Order)
```

No state lies between two of the lines, so "no line of a cancelled order is held" holds. Without `.each` a call
releases one line, and the rule fails at two.

- **Which rows.** A line that holds a `from` value of its `transitions` is changed. A line in another state, such as a
  shipped one, is left as it is. With `sets` alone every line of the order is changed. An order without a line to
  change is cancelled too.
- **Conditions.** A condition that reads the line is asked of each line the call would change, and one line that
  fails it refuses the whole call. It does not choose the lines: to leave some alone, give them a state of their own.
- **Sums.** An amount of each line can be added to a column of the parent, or of another row the line has a key to:
  `updates(Post, Account)` with `sets(Post, Account.balance == Account.balance + Line.amount)` adds to each account
  the amounts of all its lines. The call is refused where a result is below 0.
- **Values.** `sets` gives every line the call changes one value: a literal, null, `present`, or the time of the call
  (`sets(Post, Line.posted_at == now)`). Where a rule or a condition compares that time with another or with `now`, the
  call is not supported yet; a test for null or `present` is.
- **`after(CancelOrder).assert(...)`** reads the lines the call changed.
- **`.fair(CancelOrder)`** is fairness of the call on each order, whatever its lines do.

The use case writes the parent's row too, one that is there before the call, in the same transaction. What the
checks can not read as one such step is the error `UnsupportedEach`, which gives the reason:

- a value the call chooses for each line (`chooses`, or two `transitions` from one state), and a
  `transitions(..).when(..)` on the line;
- a value copied to the line, and an amount worked out from several columns or a number: give the line a column that
  holds it;
- a transition of a row the line names, such as its product, and links of the line;
- `deletes` of the line, `.many()` in the same use case, a second entity with `.each`, or a use case that runs as
  several transactions.

At one row per entity there is no second line, so check such a rule at two or more. `verify` proves a rule on the
lines and their parent for any number of rows where it can. A rule on a total of theirs is searched up to
`--instance-count`, and its proof may stay open.

`codegen` writes one function that takes the order and its lines, and an `execute` that locks, changes and stores them in
one transaction ([A call on every matching row](./codegen.md#a-call-on-every-matching-row)).

#### Rows by their role: `.role`

<!-- constrained-by #which-key-a-join-follows -->

A use case writes one row of an entity. `updates(UC, Entity).role(role)` writes one more: the row that the key with that
role names, in a row the use case writes:

```rdra
relate(Transfer, Account, N:1).role(debit)
relate(Transfer, Account, N:1).role(credit)
transitions(Settle, Transfer.status, requested -> posted)
updates(Settle, Account).role(debit)
updates(Settle, Account).role(credit)
sets(Settle, Account.balance == Account.balance - Transfer.amount).role(debit)
sets(Settle, Account.balance == Account.balance + Transfer.amount).role(credit)
```

Both accounts change in one step, so no state lies between the two. `Settle` needs no step for a transfer that took the amount and
could not give it.

- **Lines.** `.role(role)` on a `sets` or a `transitions` says which row it writes. Each role needs its `updates` line.
- **Conditions.** `holds(Covered, Account.balance >= Transfer.amount).role(debit)` reads the row of the role before the call.
- **Two roles are two rows.** A transfer from an account to itself does not run. Where the model lets one be made, `check` reports that it
  waits for ever; refuse it where it is made, or give it a way out.
- **A new row beside an old one.** With a key from an entity to itself, a line without `.role` is of the use case's own row:

  ```rdra
  relate(Price, Price, N:1).optional().role(replaces)
  creates(ChangePrice, Price)
  updates(ChangePrice, Price).role(replaces)
  transitions(ChangePrice, Price.state, current -> ended).role(replaces)
  sets(ChangePrice, Price.until == Price.since).role(replaces)
  ```

  The last line gives the old price the `since` of the new one.
- **Two rows compared.** Compare each with a column of the row that names both: `Lot.product == Move.product`, once for each role.

What one step cannot do is the error `UnsupportedRole`, which gives the reason:

- the use case writes no row with a key of that role to the entity, or several do. Two rows that no key joins, such as two
  lessons that swap places, cannot be written in one step yet;
- the use case has `.each(..)` or `.many()` too, or runs as several transactions.

`check` explores as many rows of the entity as one call writes, two accounts here, and its `bounds:` line says so
([Per-entity instance counts](./cli-reference.md#per-entity-instance-counts)). `codegen` writes the
call as one function with an argument for each row ([A call on rows by their role](./codegen.md#a-call-on-rows-by-their-role)).

#### Choosing a value again: `chooses`

A created row takes any value of a variation column, null too when it is `@null`, unless the
creating use case `sets` it. An update keeps the value. `chooses(UseCase, Entity.column)` lets
the actor pick again:

```rdra
transitions(DraftResponse, OfficeAction.status, open -> drafted)
chooses(DraftResponse, OfficeAction.amendment)
```

It is also how a use case takes a value of any other type from its caller, such as a new name
or quantity. An update without one keeps every column, so the generated code of an
`UpdateProfile` with only `updates(UpdateProfile, PersonalInfo)` changes nothing:

```rdra
updates(UpdateProfile, PersonalInfo)
chooses(UpdateProfile, PersonalInfo.phone)
```

To limit what the caller may give, compare it in a condition as
[`given(Entity.column)`](#the-value-a-caller-gives-given).

A created row is the same: a `Bool` column with no `@default` is false and a `@null` column
null until some use case writes it. `codegen` warns of a column that none writes, since it
holds one value in every row.

- An `Int` column takes any number of its range, a `Bool` column either value, a `@null` column
  null as well. A `sets(.., E.col == present)` takes a value that is never null. A column the
  checks do not track, such as a required `String`, changes no verdict; `codegen` still makes it
  an input.
- After the use case the column holds any value, one run per value, in `states`, `check`, and
  TLA+ (`\E v \in {"limited", "free"} : ...`). Two `chooses` in one use case are independent.
  Each run carries the use case's other effects.
- A `chooses` counts as a write of the entity, with no CRUD edge needed. On the creating use
  case it changes nothing for a variation column; an `Int` or `Bool` column takes the given
  value in place of its default.
- It is not `sets(.., E.col == any)`: a variation may have a value `any`, and `sets` fixes one
  value.
- On a use case that creates the row, `chooses(Register, Product.sku)` says that the caller gives
  the key, and that a call with the key of an existing row is refused. `@generated` says that
  each new row is issued one. `verify` takes both as unique
  ([Unique column sets](./state-derivation.md#unique-column-sets)), and the traces of
  `codegen --conformance` call the use case again with a taken key.
- To offer some values of a variation, list them, one `chooses(UC, E.col, value)` each, and the
  generated function refuses the others (`Choice_<E>_<col>`); to offer one only in some states, guard it with `.when` (below).

| Diagnostic | When |
|---|---|
| `ChoosesNotVariation` | The column is an inline `Enum` (pick the next state with several `transitions` arms), or a value is listed for a column no variation types. The hint names the form. |
| `ChoosesKey` | The column is of a foreign key (move the row with `relinks`), or of the primary key of a row the use case does not create. |
| `InvalidChoosesColumnRef` | The second argument is not `Entity.column`. |
| `UndefinedSymbol`, `UnknownColumn` | An unknown entity or column. |
| `ChoosesAndSets` | The use case both `chooses` and `sets` the column. |
| `DerivedColumnWritten` | The column is `@derived`. |

#### Guard one value: `.when`

<!-- constrained-by #guard-one-arm-when -->

`chooses(UseCase, Entity.column, value)` lines of one use case and column list the values the
actor may pick; `.when(Condition)` offers a value only while the condition holds. A final
office action admits only a limited amendment (特許法17条の2):

```rdra
condition FirstNoticeOnly "最初の拒絶理由通知である"
holds(FirstNoticeOnly, OfficeAction.kind == first)

chooses(DraftResponse, OfficeAction.amendment, free).when(FirstNoticeOnly)
chooses(DraftResponse, OfficeAction.amendment, limited)
```

- Only the listed values are choices. A value-less line beside value lines is
  `ChoosesMixedForms`.
- A guarded value is a choice only while its guard holds, read as an arm's guard is
  ([Guard one arm](#guard-one-arm-when)): on the state the use case starts from (a guard on the
  chosen column sees the old value, unless it writes `given(..)`), and on a created row after the step. Among enabled values
  the choice is free.
- No enabled value, no run. A value listed twice is enabled by either line (an unguarded line
  lifts the guard).
- On the creating use case the listed values restrict the creation's choice.

| Diagnostic | When |
|---|---|
| `InvalidVariationValue` | Not a value of the variation; the hint lists them. |
| `QuotedValue` | A quoted value (`chooses(UC, E.col, "a")`); write it bare. |
| `ChoosesWhenWithoutValue` | `.when` on the value-less form; write the value, or `applies_to(Cond, UC)`. |
| `WhenRequiresCondition`, `WhenConditionWithoutBody` | As for an arm. |
| `ValueNeverChosen` (warning, `Choice_<UseCase>_<Entity>_<column>_<value>`) | A guarded value never chosen while its use case runs. |

The sequence diagram writes each guard in `[...]` after its value; `list --kind condition` adds
the use case to the condition's `applies_to`; the condition diagram shows the condition
combining the variation, `derived ... from when`. `sets` takes `.when` the same way
([A value that follows a condition](#a-value-that-follows-a-condition-when)).

### Conditions

<!-- derived-from #variations -->

A `condition` is an RDRA 条件: variations and a state model tied to the use cases they apply
to. It takes one of two forms:

```rdra
// Traceability only: the links are declared.
condition CopayCappedAtLimit "窓口負担は負担割合で計算し、限度額情報があれば限度額までとする"
combines(CopayCappedAtLimit, BurdenRatio)           // 条件 to バリエーション
combines(CopayCappedAtLimit, Appointment.status)    // 条件 to 状態モデル
applies_to(CopayCappedAtLimit, CalculateVisitBill)

// With a body: the links are derived from the columns it names, and it guards.
condition UnreferredFirstVisit "紹介状なしの初診で、除外に当たらない"
holds(UnreferredFirstVisit, Charge.kind == selectedtreatment, Appointment.referral == unreferred)
applies_to(UnreferredFirstVisit, ApplySelectedTreatmentFee)
```

**`combines`.** The second argument is a variation or `Entity.column`. A two-part name is tried
as a variation through the imports first (`shared.BurdenRatio`), then as a column; both matching
is `AmbiguousCombinesTarget` (`variation::Name` picks the variation). A column must be a
lifecycle column, moved by some `transitions` anywhere in the files; an attribute is
`ConditionCombinesAttribute`.

**`holds`.** A comma list of comparisons, AND-ed, each naming its entity; `check` validates the
entity, column, and value (`InvalidVariationValue`, `InvalidEnumVariant`). A choice is
`Entity.column in (a, b)` and its negation `not in` ([Set membership](#set-membership-in-and-not-in));
no other disjunction or negation exists. A second `holds` is `ConditionSecondBody`; `combines`
with `holds` is `ConditionCombinesWithBody`.

```rdra
holds(PriorityBasePending, PatentApplication.status in (filed, formality_order, examining))
```

**Links.** One function, `condition_edges`, gives a condition's links: with a body, an operand
on a variation-typed column links the variation, and one on a lifecycle column links the state
model (also inside `.has` / `.none`); without a body, the `combines`. `list --kind condition`,
the diagrams, and `lint` all read it. A body that names neither and guards no use case is `lint`
`condition-no-rdra-anchor`. A body that guards (by `applies_to` a use case or API, `.when` on an
arm or value, or a rule's `.when(Cond)`) is not flagged, even on `Bool` or nullable columns.
`applies_to(Condition, System)` adds no guard and exempts nothing. Do not compare the state the
use case moves from just to anchor it; the transition requires it already.

**Guards.** A body applied to a use case lets it run only where every comparison holds;
applied to an API, it guards each use case that invokes it. `states`, `check`, and the TLA+
export read the same guard. In a split use case ([Runs](./state-derivation.md#runs)), a body
applied to the use case is the precondition of the run, carried and read by the first step; a
body applied to an API is on that API's step. No later step re-reads it.

- A comparison on an entity the use case writes reads that row. On a created entity it tests
  the new row after the step, so it constrains the creation: `UnreferredFirstVisit` lets the use
  case create only a `selectedtreatment` charge.
- A comparison on any other entity needs some present row that meets it; comparisons on one
  such entity share a row. A direct `relate` links that row to the rows it relates to; with no
  `relate` it is independent.
- `.along(A, B, C)` names the path instead: the guard reads the row of each path entity the
  keys join, starting from the bound row. Only the hops link. A `.role(role)` after it picks a
  hop's key ([Which key a join follows](#which-key-a-join-follows)).
- A compared entity no key joins to a bound row is the warning `UnjoinedGuardRead`: any row
  anywhere satisfies it. The warning names the `.along` of the shortest key path, or writing the
  entity in the use case.
- A body on a use case that writes nothing is `UnbindableCondition`. A column the body reads
  that no use case writes is the warning `UnwrittenConstrainedVar`. A condition with no body is
  a trace link and guards nothing.

```rdra
// The claim is completed only when the settlement of its own case is agreed.
holds(SettlementSigned, Settlement.status == agreed).along(Claim, ClaimCase, Settlement)
applies_to(SettlementSigned, CompleteClaim)
```

**Branching paths.** A path may end in a brace of sibling entities: `.along(A, B, {C, D})`
follows `A` to `B` once, then joins `C` and `D` each from that `B` row. Each path entity is one
row, so a body that compares `C` and `D` reads two siblings of the same parent. Two conditions
with paths `.along(A, B, C)` and `.along(A, B, D)` read the same `B` when the use case binds
`B` (it writes the row, or binds it as the parent of a row it writes), or binds `A` and `B` is
`A`'s parent on the hop's key; otherwise each condition finds its own `B`.

```rdra
// The microblog starts a refresh only for a grant whose access token expired and whose
// refresh token family is live.
holds(CanRefresh, AccessToken.status == expired, RefreshToken.status in (active, rotated)).along(AppSession, Grant, {AccessToken, RefreshToken})
applies_to(CanRefresh, StartRefresh)
```

- The brace ends the path, after at least one entity, and only a `holds` body takes it
  (`AlongBranchOutsideHolds`, `AlongBranchWithoutStem`). `.role(role)` after the `.along`
  picks the key of any hop, the braced ones included.
- A brace of one entity is the path without the brace: `.along(A, {B})` is `.along(A, B)`.
- A braced entity named twice, or already on the path, is the error `AlongBranchRepeated`. The
  guard reads one row per entity, so a second branch to it would join the same row, never a
  second one.
- A `.has` / `.none` / `.at_most` / `.at_least` / `.exactly` that counts an entity on a branching
  path is `AlongBranchCounted`: count it along a path with no brace, in a condition of its own.
- Unknown entities in a brace, and a braced entity no key joins to the entity before the brace,
  are reported as on a plain path.
- An `after(UC).assert` atom on a braced entity reads the row the guard joins, through the
  entity before the brace.

**Bare entities.** An entity in place of a comparison reads its row and asks nothing of its
columns, for a body that is about the related rows alone:

```rdra
condition Free "予約のない席"
holds(Free, Seat).none(Reservation.status == held)
applies_to(Free, Reserve)
```

#### The value a caller gives: `given`

A condition reads a row that the use case updates as it was before the step, but for a key that the step
[links or moves](#linking-moving-and-unlinking-an-existing-child-links-relinks-unlinks): a join over it leads to
the new parent. `given(Entity.column)`
in a comparison of `holds` is the value the caller gives the column in this call:

```rdra
entity Listing "Listing" { id: Int @pk  price: Int @default(0)  most: Int @default(5) }
usecase RaisePrice "Raise the price"
chooses(RaisePrice, Listing.price)

condition Higher "Above the present price, up to the most it may be"
holds(Higher, given(Listing.price) > Listing.price, given(Listing.price) <= Listing.most)
applies_to(Higher, RaisePrice)
```

- It stands on either side of a comparison, with every operator, and the other side may be a
  column of the row or of another entity the body reads, a value, a list, `null` or `now`.
- `check`, `verify`, TLA+ and z3 let the caller give only such values. A generated function returns
  `Rejected` for any other.
- Each use case the condition guards takes the value: it `chooses` the column, or creates the row.
  On a created row `given(E.col)` and `E.col` are one value, since a condition reads that row as the
  step leaves it.
- As the `.when(Cond)` of a `transitions` arm, a `sets` or a `chooses` value, it picks the arm or the
  value by what the caller gives: `transitions(Settle, Lot.status, open -> sold).when(Enough)`.
- On a `@version` column, `given(E.version)` is the version the caller last saw, which every use case that updates
  or deletes the row can ask for without a `chooses`. The one form is
  `holds(Fresh, Doc.version == given(Doc.version))`: the generated function takes the version as an argument, beside the row's id, and
  returns `Rejected` when the row has another, so of two people who edit one version the second is refused. Show the
  version with the row and take it back in the request: that of a row read again for the call always fits, and checks
  nothing. The caller can always give the version the row holds, so for `check` and `verify` the comparison is true. The conformance
  traces try each such call with an old version too. `lint` names the use cases without it (`version-unchecked`).
- A rule reads rows, not calls, so `forbidden`, `invariant`, `required`, a `property` and a `@check`
  take no `given(..)`, and neither does a `.has(..)`, `.none(..)` or count.
- `given` is no reserved word: a column may still have the name.

| Diagnostic | When |
|---|---|
| `GivenNotTaken` | A use case the condition guards neither `chooses` the column nor creates the row. |
| `SeenVersionMisused` | A condition on the version the caller last saw picks an arm or a value, or guards a use case that creates the row or `chooses` the version. |
| `RuleWhenConditionScope` | A rule's `.when(Cond)` names a condition that reads `given(..)`. |
| `UnsupportedComparison` | A use case of several transactions checks the condition in one that does not write the row; apply it to the API of the one that does. |
| a syntax error | `given(..)` outside a comparison of `holds`. |

**Quantified bodies.** A body may end in `.has(Related.col == v)` or `.none(Related.col == v)`:
some, or no, related row matches. A bare entity, `.has(Related)` / `.none(Related)`, reads only
the link. The rows are the present rows of the related entity that a relate links to each
row the body compares or its `.along` path names (every row when no relate joins them). Any
other row the use case writes or reads, such as one a second condition compares, links none.
The rows are read before the use case runs: a row it creates is not among them, and a row it
updates is read as it was. The counted row is its own instance,
even when the body also reads its entity. `.none(Related.status in (<every value>))` is
`.none(Related)`; write the latter. When two keys join, `.role(role)` names one.

```rdra
condition NoActiveAssignment "有効な割当がない証明書だけ失効できる"
holds(NoActiveAssignment, ClientCertificate.status == active).none(TerminalCertAssignment.status == active)
applies_to(NoActiveAssignment, Revoke)
invariant(ClientCertificate).when(status == revoked).none(TerminalCertAssignment.status == active)
```

Without the guard on `Revoke`, the invariant fails
(`samples/formal-verification/quantifier_guard.rdra`).

- `.at_most(n, Related...)`, `.at_least(n, Related...)`, `.exactly(n, Related...)` count the
  same rows and compare with `n`, 1 to 255; each row counts once
  ([Counted quantifiers](#counted-quantifiers)):
  `holds(ShelfUnderLimit, Shelf.open == true).at_most(2, Copy.status == open)`.
- `.same(col, ...)` after one of these calls counts only the other rows that hold the same
  values in these columns as the row of that entity the body reads:

  ```rdra
  // One follow for each pair of users: the columns of `@unique(follower_id, followee_id)`.
  holds(NotFollowing, Follow).none(Follow).same(follower_id, followee_id)
  applies_to(NotFollowing, FollowUser)
  ```

  The body names the counted entity beside its other conditions. On a row the use case creates,
  that is the new row as it is stored; on a row it updates, the row itself is not counted. A
  key column compares the row the key names, and a key over several columns is listed whole. A
  null equals nothing, as in `@unique`. A `String` column has no value in `verify`, so naming one
  is `UnsupportedComparison`.
- `.below(col)` and `.above(col)` count only the other rows whose value in the column is lower, or
  higher, than that of the body's row. They stand where `.same` does, and beside it:

  ```rdra
  // Call the first in the queue: nobody waits in it with a lower ticket.
  holds(First, Entry.status == waiting).none(Entry.status == waiting).same(queue_id).below(ticket)
  applies_to(First, Call)

  // A bid beats every other of its listing.
  holds(Highest, Bid).none(Bid).same(listing_id).above(amount)
  applies_to(Highest, Award)
  ```

  Each takes one `Int`, `Money`, `Decimal`, `Date` or `DateTime` column. Without `.same` the rows of
  the whole table count. Two rows of one value are neither below nor above each other, so either of two
  entries with one ticket can be called; `@unique(queue_id, ticket)` leaves one. A null is neither lower
  nor higher.
- A `.has` / `.none` whose entity a `.along` path names, and the body does not compare, counts
  along the path: the rows of that entity, and of every path entity back to the nearest bound or
  compared one, that the hops' keys chain to. `.none` holds when no chain reaches a matching row
  (no chain at all passes); `.has` when some chain does. A `.role` after the quantifier is not
  read on a counted entity. An entity the body compares stays a witness even if a quantifier
  names it. A path that names the counted entity before any bound or compared entity, goes past
  it to an entity nothing counts, or joins a compared entity through it is
  `UnbindableCondition`, and the error says how to write it.

```rdra
// A member withdraws while no loan on any of their cards is open.
holds(NoOpenLoan, Member.status == active).none(Loan.status == open).along(Member, Card, Loan)
applies_to(NoOpenLoan, Withdraw)
```

**Writes.** A use case that writes two entities related only through one it does not write
(`Account` and `Store` through `Device`) is the warning `UnjoinedWrite`: one run may write rows
of different `Device` rows. Write the entity between (`updates(Register, Device)`), or mark a
write meant as a row of its own with `.apart()`: `updates(Register, Store).apart()`.
`.apart()` takes no argument: with one it is `ApartRequiresNoArguments`.

### RDRA lint rules

<!-- derived-from #conditions -->
<!-- constrained-by ./rdra-ish-interpretation.md#the-rdra-sheets-不整合-columns -->

The RDRA definition sheet has 15 不整合 columns, each a check that something is referenced but
undefined or defined but connected to no BUC. `crates/rdra-ish-core/src/rdra_rules.rs` holds
them as one table, `RDRA_RULES`: the sheet column, the mechanism, a hint, and a witness model a
unit test loads to prove the row fires.

| Mechanism | What it checks | Where it shows |
|---|---|---|
| `Resolver` | The name is referenced but undefined; the row names the diagnostic that covers it. | `check` and `lint` error |
| `BucReach` | Every element of the kind is in the forward closure of some BUC (`reachable_from_buc`), or is the `from` of a relation into it (an actor that performs a use case, a condition that applies to one, a timer that triggers one). A variation also counts when it types a column of such an entity. Replaces `orphan-node` for its kinds. | `lint` warning |
| `TransitionUseCaseInBuc` | Every use case a `transitions` names is in a BUC's closure. | `lint` warning |

| Rule id | Sheet | Column | Mechanism | Fix |
|---|---|---|---|---|
| `rdra-buc-actor-undefined` | BUC | アクター | Resolver `UndefinedSymbol` | declare the actor or fix the name |
| `rdra-buc-extsystem-undefined` | BUC | 外部システム | Resolver `UndefinedSymbol` | declare the extsystem or fix the name |
| `rdra-buc-information-undefined` | BUC | 情報 | Resolver `UndefinedSymbol` | declare the entity or fix the name |
| `rdra-buc-condition-undefined` | BUC | 条件 | Resolver `UndefinedSymbol` | declare the condition or fix the name |
| `rdra-info-related-undefined` | 情報 | 関連情報 | Resolver `UndefinedSymbol` | declare the related entity |
| `rdra-info-statemodel-undefined` | 情報 | 状態モデル | Resolver `UnknownColumn` | name an existing Enum column |
| `rdra-info-variation-undefined` | 情報 | バリエーション | Resolver `UnknownColumnType` | declare the variation or use an inline Enum |
| `rdra-state-uc-undefined` | 状態 | 遷移UC | Resolver `UndefinedSymbol` | declare the use case |
| `rdra-state-target-undefined` | 状態 | 遷移先状態 | Resolver `InvalidEnumVariant` | use a declared Enum variant |
| `rdra-cond-variation-undefined` | 条件 | バリエーション | Resolver `UndefinedSymbol` | declare the variation |
| `rdra-cond-statemodel-undefined` | 条件 | 状態モデル | Resolver `ConditionCombinesAttribute` | combine a lifecycle column |
| `rdra-actor-no-buc` | BUC | アクター 未接続 | `BucReach` actor | `performs(Actor, UseCase \| Buc)`, or delete the actor |
| `rdra-extsystem-no-buc` | BUC | 外部システム 未接続 | `BucReach` extsystem | `raises` or `triggers` through an event a BUC uses, or delete it |
| `rdra-entity-no-buc` | BUC | 情報 未接続 | `BucReach` entity | reach it from a use case through an API, or delete it |
| `rdra-condition-no-buc` | BUC | 条件 未接続 | `BucReach` condition | `applies_to(Condition, UseCase)`, or delete it |
| `rdra-variation-no-buc` | rdra-ish | (none) | `BucReach` variation | type a column of a reached entity with it, or delete it |
| `rdra-timer-no-buc` | rdra-ish | (none) | `BucReach` timer | `triggers(Timer, UseCase \| Buc)`, or delete it |
| `rdra-transition-uc-no-buc` | rdra-ish | 遷移UC は BUC シートで定義 | `TransitionUseCaseInBuc` | `contains(Buc, UseCase)` for the transitioning use case |

### `relate` and FK generation

```rdra
relate(OrderLine, Order, N:1)                     // OrderLine.order_id
relate(Shipment, Order, 1:1)                      // Shipment.order_id, unique
relate(Order, Product, N:M).via(OrderProduct)     // OrderProduct.order_id, OrderProduct.product_id
relate(Stock, Bin, N:1)                           // Bin @pk(site, shelf): Stock.bin_site, Stock.bin_shelf
relate(Order, Address, N:1).role(ship_to)         // Order.ship_to_id
```

`relate(Child, Parent, Card)` declares an ER relationship and generates the child's key
columns, `{role}_{parent key column}` per parent key column. The role defaults to the parent id
in lowercase (`customeraccount_id`). `Card` is `1:1`, `1:N`, `N:1`, or `N:M`, unquoted. In `N:1`
the left is the child; in `1:N` the right; in `1:1` the left, its key marked unique. The
cardinality drives the ER notation and the key graph that transaction inference uses.

- **Options.** `.optional()` makes the key nullable (`fk_optional`): the child may exist
  unlinked in the lifecycle and TLA+; a mandatory key may not. `.on_delete(action)` and
  `.on_update(action)` take `cascade`, `restrict`, `set_null`, `set_default`, or `no_action`
  (else `UnknownRefAction`); see [Deleting a parent](#deleting-a-parent).
- **`N:M`** needs `.via(Junction)`, a third entity. The model keeps the logical edge and
  synthesizes `relate(Junction, A, N:1)` and `relate(Junction, B, N:1)` (keys, a composite
  unique on the pair when missing, owner links, ER crowfoot, `.along` paths); options apply to
  both keys. Writing the two `N:1` relates yourself is the same, and synthesis skips edges that
  exist. The pair is checked as `Unique_OrderProduct_order_id_product_id`; a use case that
  creates a junction row needs a guard that keeps the pair free
  ([Unique column sets](./state-derivation.md#unique-column-sets)).
- **`.role(name)`** names the key: columns `ship_to_id`, owner `Order._owner_ship_to`. Two keys
  from one child to one parent need distinct roles.
- **`.key(col, ...)`** adopts columns the child declares instead of generating them, one per
  parent key column in order, of the same type. They keep their names, take the key's
  nullability and (single-column `1:1`) uniqueness, and are the key in every output; in the
  lifecycle they are the owner, not a state column. A rule, a condition or a property reads an
  adopted column as null or present, where null is an unlinked optional key, and compares it
  with `==` or `!=` with a key to the same parent or with the parent column it names
  ([Comparing keys](#comparing-keys)). A comparison of it with a value, another column or an
  Int is `UnsupportedComparison`; `unchanged` of it reads the owner, so a relink changes it.
  A key column that `relate` generates is no column of the entity to a rule
  (`unknown column`): declare it and adopt it.
- **`.references(col, ...)`** makes the key refer to parent columns other than the primary key:
  `.references(sku)` gives `product_sku`, typed as `sku`. They must be a unique set of the
  parent (its `@pk`, a `@unique(...)`, or one `@unique` column). `.key(...)` then adopts one
  column per referenced column.

| Diagnostic | When |
|---|---|
| `NMRelation`, `SelfNMRelation`, `ViaMustBeDistinct` | `N:M` without `.via`, `relate(A, A, N:M)`, or `.via` equal to an end. |
| `DuplicateRelateRole` | Two keys of one child have the same role. |
| `FkConflict` | The child already declares a column under a generated name; name the key with `.role` or adopt the column with `.key`. |
| `KeyArity` | `.key(...)` names another number of columns than the parent key has. |
| `KeyColumnUndefined` | `.key(...)` names a column the child does not declare. |
| `KeyTypeMismatch` | An adopted column's type differs from the parent key column's. |
| `KeyColumnShared` | An adopted column already holds another relate's key. |
| `KeyOptionOnManyToMany` | `.role` or `.key` on `N:M`; write the junction's keys as two `N:1` relates. |
| `UnknownRefAction` | An unknown `.on_delete` / `.on_update` action. |
| `ReferencesNotUnique` | `.references(...)` names columns that are not the primary key or a unique set. |
| `OptionalRequiresNoArguments` | `.optional(...)` with arguments. |
| `RelateOptionArguments` | `.role`, `.on_delete` or `.on_update` without exactly one name, or `.key` or `.references` without one or more: a second argument, an expression (`X.s == b`), a dotted name or an empty call. |

#### Comparing keys

`==` and `!=` between two single-column keys to one parent column, or between such a key and that
parent column, compare the rows they name. That states who may act on what:

```rdra
entity User "利用者" { id: Int @pk  tenant_id: Int }
entity Request "申請" { id: Int @pk  tenant_id: Int  requester_id: Int  approver_id: Int @null }
relate(User, Tenant, N:1).key(tenant_id)
relate(Request, Tenant, N:1).key(tenant_id)
relate(Request, User, N:1).role(requester).key(requester_id)
relate(Request, User, N:1).optional().role(approver).key(approver_id)

links(Approve, Request, User).role(approver)
condition OthersRequest "同じテナントの、本人以外の申請"
holds(OthersRequest, User.id != Request.requester_id, User.tenant_id == Request.tenant_id)
applies_to(OthersRequest, Approve)
forbidden(Request, Request.approver_id == Request.requester_id)
```

An unlinked key is null, so it equals no key and differs from every one ([Null](#null)). The other
operators are `UnsupportedComparison`, and so are a column of a key over several columns and
keys to different parents.

#### Which key a join follows

<!-- constrained-by #relate-and-fk-generation -->

A statement that reads two related entities joins them through a key: an `.along(A, B)` hop (on
a `forbidden`, `invariant`, `property`, or `holds`), a `.has` / `.none`, the link between an
entity a `holds` body compares and an entity the guarded use case writes, a copy
(`sets(UC, E.col == F.col)`), and `links` / `relinks` / `unlinks`. One rule
(`SemanticModel::join_key`) resolves each, so `check`, `states`, the TLA+ export, and `verify`
read the same rows:

- One key between the two entities, either direction, is the join; no selector is needed.
- Several keys need `.role(role)`, which names a key by its role, or by its parent id when it
  has no role (`.role(Order)` for `relate(Line, Order, N:1)`; case-insensitive).
- Several keys and no selector naming exactly one is `AmbiguousOwnerLink`: the error names the
  candidate roles and the statement with `.role(<first role>)` added, and the join stays
  unlinked.

`.role` names the same row whether or not the use case binds the entity. A use case that creates
a child under two keys to one parent it does not write (`ship_to`, `bill_to`) binds one parent
row per key, possibly different; a comparison or copy source on that parent reads the row of the
key its `.role` names.

A parent the use case writes joins a child it writes through one key the same way. With one key,
the written row is the child's parent on it. With several, it is the parent only on the keys a
`.role` of the use case names (of a `holds` guard applied to it, or of a copy in it); on the
other keys a created child takes a parent row of its own and an updated child keeps its row. So
`holds(BillsEast, Address.region == east).role(bill_to)` on a use case that updates the billing
address and ships the order reads the `bill_to` address, and the order may ship to another.
With several keys and no `.role` naming any, it is `AmbiguousOwnerLink`; the error names the
`holds` body or copy to fix, or says a guard or copy must name the key.

| `.role(role)` written after | Picks the key of |
|---|---|
| `.along(A, B, ...)` | each hop several keys join |
| `.has(...)` or `.none(...)` | the link from the counted row to the rows the condition compares |
| `holds(Cond, ...)` itself, before any `.has` / `.none` | the link between a compared entity and the guard's other entities |
| `sets(UC, E.col == F.col)` | the key from the target row to the source row |
| `links`, `relinks`, `unlinks(UC, Child, Parent)` | the key from the child to the parent |

```rdra
relate(BusinessPermit, PermitApplication, 1:1)                       // registered under
relate(PermitApplication, BusinessPermit, N:1).optional().role(renews)

holds(NoPermitYet, PermitApplication.kind == new).none(BusinessPermit).role(PermitApplication)
holds(RenewsValidPermit, BusinessPermit.status == valid).role(renews)
forbidden(BusinessPermit, PermitApplication, BusinessPermit.business_type != PermitApplication.business_type).along(BusinessPermit, PermitApplication).role(PermitApplication)
```

| Diagnostic | When |
|---|---|
| `AmbiguousOwnerLink` | Several keys join two entities and no `.role` names one. The lifecycle reports it for a guard, quantifier, copy, or written parent and child (per guarded use case); the analysis for `.along`. |
| `SameColumns` | `.same(...)`, `.below(...)` or `.above(...)` after no `.has`, `.none` or count, with no column name, or on an entity the body does not name; `.below` or `.above` with several columns, or with one that has no order. |
| `UnknownOwnerRole` | `.role(role)` names no key on the path, of the counted entity, of a compared entity, between a copy's target and source, or between a link's child and parent. |
| `UnjoinedGuardRead` (warning) | See [Conditions](#conditions). |
| `UnjoinedWrite` (warning) | A use case writes two entities related only through entities it does not write or bind. `check` at one instance cannot show it; `verify` at two can. |
| `RoleWithoutJoin` | `.role` on a `forbidden` or `invariant` with no `.along`, `.has`, or `.none`. |
| `RoleNotUpdated` | `.role(role)` on a `transitions`, or on a `sets` that copies nothing, where the use case has no `updates(UC, Entity).role(role)`. |
| `UpdatesRoleInvalid` | `.role` on an API's `updates`, or with several roles on one line. |
| `RoleArguments` | `.role(...)` that picks a key with an argument that is not a name (an expression, a dotted name) or with none. |
| `QuantifierAlongShape` | An `invariant` quantifier's `.along` does not run from the anchor to the counted entity, each once. The hint writes the shortest key path. |
| `QuantifierConditionScope` | An `invariant` quantifier rule compares an entity it reads no row of ([Rows a rule reads](#rows-a-quantifier-rule-reads)). |

In the LSP a role is a symbol: go to definition on `.role(renews)` opens the `relate` that
declares it, and find references and rename cover every `.role(...)` that names it. A
`.role(Order)` that names a key by its parent id references the entity `Order`.

### Cardinality ranges

```rdra
relate(OrderLine, Order, 1..*:1)    // every Order has an OrderLine
relate(Shipment, Order, 1..1:1)     // every Order has exactly one Shipment
relate(Loan, Member, 0..3:1)        // every Member has at most 3 Loans
```

The child side of a card (the `N` of `N:1` and `1:N`, the left of `1:1`) takes `lo..hi`: `lo`
is 0 or 1, `hi` is 1, 2 to 255, or `*`. `hi` of 1 stands for `1`; above 1 or `*`, for `N`. A
minimum of 1 is checked as the invariant `MinCard_<Child>_<role>`
([Checks](./state-derivation.md#checks)), a maximum above 1 as `MaxCard_<Child>_<role>`, a count
of present children as `.at_most(hi, Child)` counts ([Counted quantifiers](#counted-quantifiers)).
`0` and `*` add no check. The ER, DBML, SQL, and Mermaid outputs draw a side with a maximum as
many; no DDL states it. `fmt` prints the card as written. A parent that may have no child needs
no range; a child that may have no parent is `.optional()`.

| Diagnostic | When |
|---|---|
| `MinCardOutOfRange` | `lo` is not 0 or 1, or `hi` is not 1, 2 to 255, or `*` (`2..*:1`, `0..0:1`). |
| `MinCardOnParentSide` | A range on the parent side (`N:0..1`); write `1` and `.optional()`. |
| `MinCardOnManyToMany` | A range that makes the card `N:M` (`N:1..*`, `1..*:M`); give the junction's keys the range. |

### Query shapes

```rdra
reads(ListOrders, Order).by(customer_id, status).order(created_at.desc).page(cursor)
reads(OrderTotals, Order).by(customer_id).sum(total)
reads(OpenOrders, Order).where(status in (pending, held)).order(created_at)
reads(DailySales, Order).where(status == paid).range(paid_at).sum(total)
```

A `reads` can say how it finds its rows. `lint` names the index each read wants, and
`export --kind sql` writes the index and the `SELECT` ([SQL export](./cli-reference.md#sql-export)).

| Method | Meaning |
|---|---|
| `.by(a, b)` | Compares each column to a value: a declared column or a generated key column. |
| `.where(a == v, b in (v, w))` | Conditions that are the same at every call, written as a rule's comparisons and all required. They read the entity's own columns, not `now`. |
| `.range(a)` | Bounds one number or date column by two values of the call: from the first, up to but not including the second. |
| `.order(a, b.desc)` | The sort, first key first; `.desc` descending, bare or `.asc` ascending. |
| `.page(cursor)` | Keyset paging after the last row's sort key; needs `.order`. |
| `.page(offset)` | `LIMIT` and `OFFSET`. The sort ends with the primary key, so that rows that sort alike keep their order from page to page. |
| `.count()`, `.sum(column)` | One row: the count, or the sum of an `Int`, `Money`, or `Decimal` column. No `.order` or `.page`. |

**The index a read wants:** the entity's `@tenant` column, the `.by` columns, the sort, and for
`.page(cursor)` the primary key columns the sort does not name. A `.range` column that the sort
does not start with takes the sort's place, as an index orders by the ranged column first. A
`.where` is the condition of a partial index. An index of every row serves such a read when it
also holds the columns `.where` compares with `==`, after the equality columns; without them it
serves only a read that has a `.by` or a `.range`. An index serves it when its
leading columns are the equality columns in any order, then the sort in its direction or all
reversed. The primary key, unique sets, `@index`es, `index(...)` statements, and foreign keys
count; a read one of them serves, or the index of a longer read serves, wants nothing. An index
with a `.where` counts when the read makes each of its conditions too. Three lookups want an index with no
`reads`:

- **A timer's sweep.** A use case a timer triggers finds every row at the states its arms move
  off: the state column (its arms on one column are one lookup). The sweep reads every tenant,
  so the `@tenant` column does not lead, but an index of the tenant and the state serves it
  too, for a sweep run tenant by tenant. An actor's use case moves a row it holds: a key lookup.
- **A `.has` / `.none` over a large entity** (1,000,000 or more `rows`): the key and the columns
  it compares with `==`.
- **A guard over an unjoined entity.** A `holds` body without `.along` that compares an entity
  the use case neither writes nor joins by one key looks across the table: the `@tenant` and the
  `==` columns. When the guard means a related row, join it with `.along`.

`lint` `query-index-missing` warns at a lookup no index serves, unless the entity declares fewer
than 10,000 `rows`, and names the `@index(...)` to add, or the `index(...)` statement when the
sort mixes directions or a condition has to be the index's.

| Diagnostic | When |
|---|---|
| `InvalidQueryShape` | Wrong arguments, a method twice, or a misfit: `.page(cursor)` without `.order`, `.count()` / `.sum` with `.order` or `.page`, `.sum` on a non-number, `.range` on a column that is no number or date, `.where` that reads `now`, a `.by` column compared again by `.where` or `.range`. |
| `UnknownColumn` | `.by`, `.where`, `.range`, `.order`, or `.sum` names an unknown column. |

### Indexes over some rows: `index`, `unique`

```rdra
index(Order, customer_id, created_at.desc)
index(Order, created_at).where(status == pending)
unique(Member, email).where(status in (trial, active))
```

`@index` and `@unique` on a column cover every row in ascending order. These statements say what
the annotations have no room for. Both name an entity, then its columns: declared ones, or key
columns a `relate` generates.

| Statement | Meaning |
|---|---|
| `index(E, a, b.desc)` | An index; `.desc` descending, bare or `.asc` ascending. |
| `index(E, a).where(c == v)` | An index of the rows the conditions hold for. |
| `unique(E, a, b).where(c == v)` | No two rows the conditions hold for agree on every column. |

- `.where` takes conditions as a rule does, all required, over the entity's own columns and not
  `now`.
- `unique` is a rule: `verify` checks it as `Unique_<Entity>_<columns>_where_<condition columns>`
  under the terms of a `@unique` set
  ([Unique column sets](./state-derivation.md#unique-column-sets)). A second one over the same
  names has `_2` after it. On an entity with a `@soft_delete` column it covers live rows only,
  unless `.where` compares that column.
- `invariant(Parent).at_most(1, Child.status == active)` states the same as
  `unique(Child, parent_id).where(status == active)`. Write the first for a rule a reader looks
  for on the parent, as it takes a `.label`, and the second for a set with other columns.
- `index` changes no check. `export --kind sql` writes both
  ([SQL export](./cli-reference.md#sql-export)).

| Diagnostic | When |
|---|---|
| `InvalidIndex` | A column twice, a direction on `unique`, a second or empty `.where`, a `.where` that reads `now`, or a statement `@index(...)` / `@unique(...)` says already. |
| `UnknownColumn` | A column the entity does not have. |

### Ranges that stay apart: `no_overlap`

```rdra
no_overlap(ProviderSchedule, start_at, end_at).by(provider_id).where(blocked == false)
```

No two rows of the entity have ranges with a point in common. The range runs from the first
column up to but not including the second, so a slot may start when another ends. A null end
leaves the range open.

- The two columns are both `Int`, both `Money` or `Decimal`, both `Date`, or both `DateTime` with
  the same time zone setting.
- `.by(a, b)` compares only rows that agree on these columns. A row where one is null overlaps
  none. Without `.by`, all rows are compared.
- `.where` limits the rule to the rows its conditions hold for, as on
  [`unique`](#indexes-over-some-rows-index-unique). On an entity with a `@soft_delete` column the
  rule covers live rows only, unless `.where` compares that column.
- `verify` does not check the rule. It lists it under
  [`left to the database:`](./cli-reference.md#the-list-of-unchecked-sets). PostgreSQL holds it by
  an exclusion constraint, `NoOverlap_<Entity>_<start>_<end>`, and SQLite has none, so the
  application keeps it there ([SQL export](./cli-reference.md#sql-export)).
- It does not say that a range starts before it ends. Declare that as `@check(start_at < end_at)`.

| Diagnostic | When |
|---|---|
| `InvalidNoOverlap` | One column as both ends, ends of two types or of a type with no order, a column twice, a second or empty `.by` or `.where`, or a `.where` that reads `now`. |
| `UnknownColumn` | A column the entity does not have. |

---

## Lifecycle

`transitions` declares state machine edges, `chooses` lets the actor pick a variation value,
`sets` and `drives` declare column effects, `links` moves keys, and the
[rules](#entity-state-constraints) say which combinations must never or must always hold.
`states` derives the reachable patterns, `check` checks the rules, and `verify` also checks the
temporal properties.

### `transitions` and the state machine

```rdra
transitions(CancelOrder, Order.status, pending -> cancelled)
transitions(ExpireOrder, Order.status, pending -> cancelled)
transitions(CancelOrder, Order.status, (pending, held, confirmed) -> cancelled)
```

`transitions(UseCase, Entity.column, from -> to)` is one edge of the column's state machine,
driven by the use case: the 遷移UC column of an RDRA state sheet. The column is an `Enum`; the
states are its values, matched case-insensitively. Each use case that drives an edge gets its
own line.

- `(a, b) -> z` is one arm per listed source, as if each were its own line, everywhere (`check`,
  `states`, the diagrams, `list --kind transition`, TLA+); a `.when` after it guards each. `(a)
  -> z` is `a -> z`. There is no `*`: write the sources out.
- **A choice.** Several arms of one use case from one state on one column: one run takes exactly
  one, and the actor decides. Every arm carries the rest of the use case (its `sets`,
  `creates`, `deletes`, and other transitions). Two choice columns choose independently (four
  runs for two pairs); to tie values together, split the use case. Guards applied to the use
  case guard every arm, and it runs only from a state an arm leaves. `after(UC).assert` must
  hold after every arm.
- A repeated arm is one arm. Arms from different states are one move per state.
- A `sets` is not a choice: two `sets` of one column with different values are
  `ConflictingEffects`.
- The first argument is a use case. An event (the earlier form) is `TypeMismatch`, whose hint
  names the use case to write and `scripts/migrate-phase3.py`, which rewrites a model to one line
  per raiser. A column that is not an `Enum` is `TransitionsColumnNotEnum`.

#### Several lifecycle columns on one entity

```rdra
entity Disposition "不利益処分" {
  id: Int @pk
  status: Enum(noticed, decided, finalized) @default(noticed)
  publication: Enum(unpublished, published, ended) @default(unpublished)
}
transitions(Decide, Disposition.status, noticed -> decided)
transitions(Publish, Disposition.publication, unpublished -> published).when(Decided)
transitions(EndPublication, Disposition.publication, published -> ended)
```

- Each `Enum` column a `transitions` names is its own state model, with its own witnesses,
  deadlocks, and state-diagram block. The columns move independently; `check` and TLA+ explore
  them together, so any guard or rule may read any of them.
- A state names its column when the entity has several: `Disposition_publication_published`
  (`state__Disposition_publication_published`). With one, `{Entity}_{value}`.
- A use case that moves two columns takes one arm of each in one step, and runs only where both
  have an arm. `Go` with `a -> b` on `status` and `y -> z` on `period` does not run at `(a, x)`.
  Add an arm per state it should move from (`x -> z`); a self-loop `x -> x` lets it run and
  leaves the period, which may then be a `Deadlock_E_period_y`.
- `codegen` tags each state type by `status`, else a `*_status` column, else the first lifecycle
  column by name; the others are fields.

#### Guard one arm: `.when`

```rdra
condition RightsAcquired "会社が特許を受ける権利を取得している"
holds(RightsAcquired, InventionDisclosure.right_acquired == true)

transitions(DecideFiling, InventionDisclosure.status, searched -> decided_file).when(RightsAcquired)
transitions(DecideFiling, InventionDisclosure.status, searched -> decided_secret)
transitions(DecideFiling, InventionDisclosure.status, searched -> decided_abandon)
```

- An arm with `.when(Condition)` is enabled only while the condition's body holds on the state
  the use case starts from. The body reads the arm's instance and other entities as an
  `applies_to` body does.
- The use case runs when some arm is enabled and its `applies_to` guards hold; among enabled
  arms the choice is free. Above, the committee can always keep the invention secret or drop
  it, and can file only once the right is acquired.
- `.when` takes one condition, once; put several comparisons in its body.
- Unlike `applies_to(Cond, UC)`, which guards every step from every state, `.when` guards one
  arm; the use case still takes its other arms while it fails.
- One arm declared twice with different guards is enabled when either holds.
- The state diagram writes the guard in `[...]` after the label; the sequence diagram heads the
  arm's `alt` branch with it; `list --kind transition` adds it to `guards`; the condition
  diagram shows the condition combining the state model, `derived ... from when`.

| Diagnostic | When |
|---|---|
| `WhenRequiresCondition` | `.when` with no argument, two, twice, or not a condition. |
| `UndefinedSymbol` | An undefined name. |
| `WhenConditionWithoutBody` | A condition with no `holds` body. |
| `ArmNeverTaken` (warning, `Arm_<UseCase>_<from>_<to>`) | A guarded arm never taken while its use case runs and some instance is at its `from`. |

### Linking, moving and unlinking an existing child: `links`, `relinks`, `unlinks`

```rdra
relate(Case, Handler, N:1).optional()
creates(OpenCase, Case)
transitions(Assign, Case.status, new -> assigned)
links(Assign, Case, Handler)
invariant(Case).when(status == assigned).has(Handler).label("An assigned case has a handler")

updates(Reassign, Handler)
sets(Reassign, Handler.busy == true)
relinks(Reassign, Case, Handler)
transitions(Release, Case.status, assigned -> new)
unlinks(Release, Case, Handler)
```

The three take `(UseCase, Child, Parent)`, follow the same key (the one from the child to the
parent, or the one `.role(role)` names; see [Which key a join follows](#which-key-a-join-follows)),
and bind the parent by the same rule. Each writes the child (no `updates` line needed) and reads
the parent.

| Form | Guard | Effect |
|---|---|---|
| `links` | The child is unlinked on the key. The key must be `.optional()`. | Links it to the parent the step binds. |
| `relinks` | The child is linked. A mandatory key is allowed (the guard is then empty). | Links it to the parent the step binds; the same parent is allowed, so the move can run at one instance. |
| `unlinks` | The child is linked, to the bound parent when the step writes one. The key must be `.optional()`. | The child is unlinked. |

- **The bound parent** is the row the use case writes (`updates(Reassign, Handler)`), the row an
  earlier step of its run wrote ([Runs](./state-derivation.md#runs)), or else any present
  parent.
- A use case that only links an assigned case never runs (`Runs_<UseCase>`). `check` names the
  blocking guard: "the child is not linked to a parent yet (links)", "the child is linked to a
  parent (relinks)", "the child is linked to a parent, the bound one when the step writes it
  (unlinks)".
- Rules read the link as any other: `.has` / `.none`, `.along`, and `holds` joins see the parent
  after the step. The form itself checks no cardinality: two children linked to a `1:1` parent
  break `Unique_<Child>_<role>`, and taking the only child of a `1..*` parent breaks
  `MinCard_<Child>_<role>`. A guard such as `holds(Free, Handler.busy == false).none(Case)` keeps
  the parent free.
- On a key from an entity to itself (`relate(Folder, Folder, N:1).optional()`), `links` and
  `relinks` bind any present row, the child included. A created row starts unlinked, unless an
  earlier step of the run wrote another row of the entity, which becomes its parent. Without
  `.optional()` a created row needs a present one, so the first can never be created.
- A child the same use case creates needs no `links`: a parent the use case writes, or a `holds`
  guard that compares one, links it.

| Diagnostic | When |
|---|---|
| `LinkWithoutKey` | No key makes `Parent` the parent of `Child`; the hint declares the relate or swaps the two. |
| `LinkOnMandatoryKey` | The key of a `links` or `unlinks` is not `.optional()`. |
| `AmbiguousOwnerLink` | Several keys join the two and no `.role` names one. |
| `UnknownOwnerRole` | `.role(role)` names no key between the two. |
| `ConflictingLinks` | A second `links`, `relinks`, or `unlinks` of one use case on one key. One key linked and another unlinked is fine. |

---

## Value vocabulary for `sets`

```rdra
sets(usecase::Capture, Payment.status == captured)        // Enum: a value
sets(usecase::Enable, Switch.enabled == true)              // Bool
sets(usecase::Restock, Stock.stock == 3)                   // Int, Money, Decimal: a number
sets(usecase::Issue, Coupon.expires_at == now + days(30))  // Date, DateTime: a length of time from now
sets(usecase::Read, Mail.read_at == now)                   // Date, DateTime: the current time
sets(usecase::Login, UserAccount.last_login_at == present) // @null: present
sets(usecase::Logout, Session.token == null)               // @null: null
sets(RegisterPermit, BusinessPermit.business_type == PermitApplication.business_type)  // a copy
sets(Visit, Counter.n == Counter.n + 1)                    // Int, Money, Decimal: its own value plus k
sets(PlaceOrder, Product.stock == Product.stock - OrderLine.qty)  // Int: its own value less another column
```

`sets(UseCase, Entity.column == value)` says which value a use case leaves, not how it is
stored. The origin is a use case; an event is `TypeMismatch`, naming `scripts/migrate-phase3.py`.

| Value | Column | Meaning |
|---|---|---|
| A value name | `Enum`, variation | That value. |
| `true` / `false` | `Bool` | That value. |
| A number | `Int`, `Money`, `Decimal` | That value, within the Int range. |
| `now`, `now + days(14)`, `E.column - hours(2)` | `Date`, `DateTime` | The current time, or a date moved by a length of time ([below](#dates-and-lengths-of-time)). |
| A number | `Date`, `DateTime` | That point on the clock `now` ticks through. |
| `present` / `null` | `@null` | Non-null, or null. |
| `Entity.column` | A column of the same type | A copy (below). |
| `Entity.column + k`, `Entity.column - k` | The same column, `Int`, `Money`, `Decimal` | Its own value plus or minus `k` ([below](#adding-to-a-column)). |
| `Entity.column + Other.n`, `Entity.column - Other.n` | The same column, `Int` | Its own value plus or minus an `Int` column ([below](#adding-to-a-column)). |

- A storage type name (`timestamptz`) is no value: write `present` for a nullable column the
  use case fills (`PgTypeNameInSets`).
- A date column set to a number has a deadline too: `sets(Issue, Coupon.expires_at == 3)` makes
  `expires_at < now` false until the clock passes 3 ([Clock](./state-derivation.md#actions)). Such a
  number names no date, so the generated function asks its caller for one. Write a length of time
  where the model knows it.
- A comparison (`Stock.stock < selling`, `Order.status != paid`) or a bare column (`status ==
  paid`) sets nothing: `SetsNoEffect`, whose hint names `drives`. A set membership is
  `EffectMembership`: a use case leaves one value.
- A use case leaves one value per column: two values are `ConflictingEffects`, and so is a
  `sets` of a row the use case deletes (its columns reset to base). A `sets` of a
  lifecycle column by a use case that does not create the entity is `DoubleModeledEnum`; the
  creating use case's `sets` is the start state.

### Copying a value from another row

`sets(UC, E.col == F.src)` leaves in `E.col` the value `F.src` holds. The source is the row the
step already binds for `F`, read as a `holds` atom on `F` is ([Actions](./state-derivation.md#actions)):

- **A row the step writes** (same transaction group): an updated row before the change, a
  created row as the step leaves it. A copy within one row (`sets(UC, E.shadow == E.flag)`)
  reads that row.
- **A row an earlier step of the run wrote** (an earlier group, such as an API invoked before
  the target's), read before the step changes anything ([Runs](./state-derivation.md#runs)).
- **The target's parent** by a `relate`: a child created under a mandatory key reads the parent
  it is created under; an updated child reads the parent its key names, and waits while an
  `.optional()` key is unlinked. With two keys, `.role` names one:
  `sets(Fix, Permit.kind == Site.kind).role(home)`.

| Diagnostic | When |
|---|---|
| `UnboundCopySource` | Any other source: an entity the use case does not write that is not the target's parent; a child of the target; an entity written in a later group (order the `invokes` lines); the parent of a child created unlinked. The copy is not applied. |
| `SetsCopyMismatch` | The two columns are not one `Enum` (same values), one variation, two `Bool`, two of `Int` / `Money` / `Decimal`, two of `Date` / `DateTime`, or two `@null` `String`; a nullable source, or an arithmetic `@derived` one that reads a nullable column, with a non-null target; a `Bool` `@derived` source, or one that reads no column. |
| `SetsNoEffect` | `!=`, or a bare right-hand side (`E.qty == limit`). |
| `ConflictingEffects` | A copy and a literal of one column, two copies from different columns, or a copy into a row the use case deletes ([A deleted row keeps its keys](#deleting-a-parent)). |
| `ChoosesAndSets` | A copy and a `chooses` of one column. |
| `DoubleModeledEnum` | A copy into a lifecycle column, on the creating use case too. |
| `EffectOnNonStateColumn` | A key column as source or target. |

On a created row the copy replaces the actor's choice of a variation and the `@default`. All
engines read a copy alike; TLA+ chooses the column's value, then guards `col'[p] = source[q]`.

### Dates and lengths of time

```rdra
sets(Subscribe, Subscription.trial_ends_on == now + days(14))
sets(Renew, Subscription.ends_on == Subscription.ends_on + days(30))
sets(Remind, Reminder.at == Ticket.due_at - hours(4))
sets(Read, Mail.read_at == now)
```

The value of a `Date` or `DateTime` column is `now`, the same column, or another column of the same
type, and optionally `+` or `-` one length of time: `days(n)`, `hours(n)` or `minutes(n)`, with `n` a whole
number of at least 1. The generated function works the date out.

- `hours` and `minutes` need a `DateTime`. On a `DateTime`, `days(1)` is 24 hours, also over a change to
  summer time. There is no unit for months or years, whose length varies.
- The row of another column is found as a [copy](#copying-a-value-from-another-row)'s source. A null one leaves
  null, so the target needs `@null` too.
- The same column gives the value it held before the step. On a row the use case creates that is its
  `@default(now())`; without a default it is the error `OffsetOnCreatedRow`.
- Each line can have a [`.when(Cond)`](#a-value-that-follows-a-condition-when), beside lines that set a number, `null`
  or `present`. The generated function takes the first line that holds.
- A length of time is not for conditions: `holds(Late, Invoice.due_on + days(30) < now)` is an error. Compare
  a [derived date](#derived-dates), or keep the later date in a column.

`check` and `verify` give each length a number of marks of the model's clock, and print them:

```
clock: 4 hours = 1 mark, 8 hours = 2 marks
```

- Where the longest length is at most 4 times the greatest common divisor of all of them, the marks are exact.
- Otherwise the shortest is 1 mark, the next 2, and so on: 14, 30 and 365 days are 1, 2 and 3. The checks then
  know which of two dates that start at one time comes first, and no more. Where a use case moves a date
  that is not `now`, `MovedDateOrderOnly` warns that the order may not be the real one.
- `ClockTooShort` warns where the clock ends before the longest length does. Raise `--int-range-max`.
- A step that takes a date before the clock's first mark or past its last does not run in the model.

### Adding to a column

```rdra
sets(Visit, Counter.n == Counter.n + 1)
sets(Leave, Counter.n == Counter.n - 1)
```

`sets(UC, E.col == E.col + k)` leaves in `E.col` the value the row held before the step plus
`k`; `- k` takes `k` away. `k` is a non-negative integer literal. The column is an `Int`,
`Money` or `Decimal` column without `@null`, and the base is the same column of the same row.

The amount can be a column too:

```rdra
chooses(PlaceOrder, OrderLine.qty)
sets(PlaceOrder, Product.stock == Product.stock - OrderLine.qty)
```

Both columns are then an `Int` without `@null`, and the row of the amount is found as a
[copy](#copying-a-value-from-another-row)'s source: a row the use case writes, or the parent of the row it adds to.
An amount on a row the use case creates is the value the row gets, such as the quantity the caller
gives. It can be an arithmetic `@derived` column, such as `amount: Int @derived(qty * price)`
([Derived numbers](#derived-numbers)); one that is below 0 moves the column the other way.

On a row the use case creates, a column with a `@default` starts there, and the amount is added to it:

```rdra
entity Order "Order" {
  id: Int @pk
  total: Int @default(0)
}
sets(PlaceOrder, Order.total == Order.total + OrderLine.amount)
```

With `creates(PlaceOrder, OrderLine).many()` each line adds its own
([Several rows in one call](#several-rows-in-one-call-many)). A column without `@default` has no value
to add to, and a number written in the model needs no addition there: both are the error
`OffsetOnCreatedRow`.

One column plus or minus another can go to a third, also on a row the use case creates:

```rdra
sets(IssueInvoice, Invoice.total == Invoice.net + Invoice.tax)
sets(OpenPeriod, Period.opening == Account.balance - Account.held)
```

- All three columns are an `Int` without `@null`, and each of the two is found and read as a copy's source is.
- A row the step updates gives the values it held before the step, also where the same step writes one
  of them: with `chooses(Correct, Invoice.net)`, `sets(Correct, Invoice.total == Invoice.net +
  Invoice.tax)` adds the old `net`. For a value that always follows its columns, write
  `@derived(net + tax)` on the column instead.
- On a row the use case creates, a sum can read another: `total == net + tax` beside `grand == total +
  fee`. A use case with two that read each other gets no function.
- A number goes to the column itself only. `sets(Add, Line.no == Order.last_no + 1)` is
  `SetsOffsetUnsupported`: in a step that adds two rows, both would get one number. Keep the next
  number on the parent, copy it to the child, and add 1 to it in the same step.

- **The range.** The column takes values in the Int range of the run (`0..5` by default,
  `--int-range-max`). A step whose result would leave the range is not enabled: `+ k` runs while
  `E.col <= max - k`, and `- k` while `E.col >= k`. Two columns read alike: `A.x - B.y` runs while
  `A.x >= B.y`. Where the column written has a `@range` with numbers below 0, the run still explores
  from 0 (`RangeNotExplored_*` says so), and the generated code takes the whole range. The value never wraps and never saturates.
- **The top is the bound.** `- k`'s floor at 0 holds at every range, so z3 keeps it. `+ k`'s
  top moves with `--int-range-max`, so z3 reads `E.col + k` with no top. A rule that only the
  top keeps true (`forbidden(Counter, n > 5)`) is `ok` in BFS and TLC and z3 `unproved`; raise
  `--int-range-max` to see it fail.
- **TLA+** writes `col' = [col EXCEPT ![p] = col[p] + k]` under the guard `col[p] <= max - k`
  (or `col[p] >= k`).
- **Generated code** writes the row's value plus `k`, so it refuses what the model refuses. A
  subtraction checks the condition `Floor_<Entity>_<column>` and returns `Rejected` below 0. An
  addition checks `Ceiling_<Entity>_<column>` and returns `Rejected` past the column's ceiling,
  a named constant of the module (`CEILING_VISIT_COUNT`, Go `CeilingVisitCount`) set to the top
  of the Int range the model was checked at. The ceiling is a bound of the check, not a
  business limit: state the limit as a `@range` on the column ([Value conditions](#value-conditions)),
  or raise the ceiling in `rdra.toml` ([Code generation](./codegen.md#transition-functions-dispatchers-and-contracts)).
  The conformance traces try the calls the model refuses at the top, as `Rejected`.

| Diagnostic | When |
|---|---|
| `SetsOffsetUnsupported` | A number is added to another column than the one written, the operator is not `==`, the amount is a column and one of the columns is not an `Int` without `@null`, a column read is `@derived` and reads a nullable column or none, the column is not an `Int`, `Money` or `Decimal`, it is `@null` or `@derived`, or the line has `.when` (guard the use case with `applies_to` instead). |
| `OffsetOnCreatedRow` (error) | The use case creates the row and adds to its own column, which has no `@default` to start from; or it adds a number there, or takes the column from another. Give the column a `@default` and add a column to it, or write the value with a literal `sets`. |
| `ConflictingEffects` | An addition beside a literal, a copy or another addition of the same column. |
| A parse error | `+` or `-` anywhere but the second argument of `sets`. |

### A value that follows a condition: `.when`

<!-- constrained-by #guard-one-value-when -->

```rdra
sets(ExtendPeriod, Extension.due_on == 3).when(ExpertInquiry)
sets(ExtendPeriod, Extension.due_on == 2).when(DisasterArea)
```

`sets(UseCase, Entity.column == value).when(Condition)` leaves the value only while the
condition's body holds, so the row's own columns pick what the use case leaves.

- The guard reads as a `chooses` value guard does ([Guard one value](#guard-one-value-when)): a
  created row after the step (it sees the value the actor picks), an updated row on the state
  the use case starts from.
- The lines of one column are one choice: the use case leaves the value of a line whose guard
  holds. No line enabled, no run. Two lines that hold at once each leave their value, one run
  each, so keep the guards disjoint. A value two lines give is enabled by either.
- All engines read the lines as a guarded `chooses`; TLA+ picks the value, then guards `\/
  (col'[p] = v /\ guard)` over the lines. The diagrams draw a `when` edge derived `via sets
  Entity.column value`; the sequence diagram writes the guard in `[...]` after the value.

| Diagnostic | When |
|---|---|
| `ConflictingEffects` | An unguarded `sets` or a copy of the column beside a guarded line. |
| `ChoosesAndSets` | A `chooses` of the column. |
| `SetsWhenOnCopy` | `.when` on a copy; guard the use case with `applies_to` instead. |
| `WhenRequiresCondition`, `WhenConditionWithoutBody` | As for an arm. |
| `ValueNeverChosen` (warning, `Choice_<UseCase>_<Entity>_<column>_<value>`) | A guarded value never left while its use case runs. |

### Driving comparison propositions with `drives`

```rdra
drives(Sell, Stock.stock < selling, true)     // after Sell, stock < selling holds
drives(Refund, Stock.stock < selling, false)  // after Refund, it does not
```

A comparison proposition (`stock < selling`, `expired_at < now`) is evaluated on its columns'
Int values over `0..5` and on `now`; `sets` on the columns moves it. When the model does not
track the values, `drives(UseCase, Entity.column op rhs, true | false)` drives its truth
instead. Once any `drives` names a comparison, it is a `Bool` variable only `drives` change, and
the columns no longer define it.

- `drives(Pay, Order.status == paid, true)` sets the value, as `sets` does. Driven `false`, an
  equality names no value: `DrivesFalseOnEquals`.
- A second argument that is not a comparison on `Entity.column`, or a third that is not `true` /
  `false`, is `DrivesNoEffect`. A set membership is `EffectMembership`.
- A use case whose own `sets` make the comparison the other truth is
  `ContradictoryDrivenComparison`. A use case that `sets` a column a driven comparison reads, and
  does not drive it, is the warning `DrivenComparisonColumnWritten`.
- The forms `sets(UC, E, col == v)`, `drives(UC, E, cmp, b)`, and `sets(UC, E, cmp, b)` fail to
  load with the rewrite ([Deprecated and removed forms](#deprecated-and-removed-forms)).

---

## Entity state constraints

<!-- derived-from ./state-derivation.md#temporal-anchor-assertions -->

Rules assert facts about the **reachable** states of the lifecycle: a rule is reported only
when a reachable state breaks it. This reference calls `forbidden`, `invariant`, `required`, and
`exclusive` rules, as `list --kind rule` does; a violation is the diagnostic
`ConstraintViolated`, printed under the rule's name. The kind `constraint` is an NFR guardrail.

| Rule | Shape | Name |
|---|---|---|
| `forbidden(E, c1, c2, ...)` | No reachable state meets every condition. | `Forbidden_<E>_<n>` |
| `invariant(E).when(g...).then(r...)` | Where every guard holds, every requirement holds. | `Inv_<E>_<n>` |
| `required(E, c1, ...)` | Every reachable state meets every condition. | `Required_<E>_<n>` |
| `exclusive(E, c1, c2, ...)` | No reachable state meets two or more. | `Exclusive_<E>_<n>` |

A condition is `column == value` or a [comparison expression](#comparison-expressions-in-constraints).

| Diagnostic | When |
|---|---|
| `RuleWithoutCondition` | `forbidden(Order)` or `required(Order)` with no condition. |
| `ExclusiveNeedsTwo` | `exclusive` with fewer than two conditions. |
| `InvariantWithoutConsequence` | An `invariant` with neither `.then(...)` nor a quantifier. |
| `InvariantWithoutWhen` | `.then(...)` without `.when(...)`. |
| `AfterWithoutAssert` | `after(UseCase)` without `.assert(...)`. |
| `LemmaRequiresNoArguments` | `.lemma(...)` with arguments on a `forbidden` or `invariant`. |
| `TypeMismatch` | A name or a string where a condition goes: among a rule's conditions, in `.when(...)`, `.then(...)`, `.has(...)`, `.none(...)`, `.at_most(...)`, `.at_least(...)`, `.exactly(...)` or `.assert(...)`, or after the column and value of an `invariant(E)`'s `.when(column, value)`. A `.when(Cond)` naming a condition is the one place a name stands for one. |
| `Vacuous_<name>` (warning) | The rule holds and says nothing: no reachable state has the rows it ranges over, its `.when` guards never hold, or one condition of a several-condition `forbidden` is never met; an `after` whose use case never runs; a `property` whose rows never exist or whose `leads_to` trigger never holds. A `forbidden` whose state is unreachable draws none: that is its claim ([Rules that hold vacuously](./state-derivation.md#rules-that-hold-vacuously)). |
| `AtBound_<name>` (warning) | The rule holds for the numbers the run has, and a number it lacks may break it ([Constants of the model](./state-derivation.md#constants-of-the-model)). |

### Labelling a rule

```rdra
invariant(Appointment).when(status == checkedin).then(checked_in_at == present).label("A checked-in appointment records when the patient arrived")
```

`.label("...")` names a rule in the business's words: on `forbidden`, `invariant`, `required`,
`exclusive`, and `after(...).assert(...)`, one entity or several. It takes one quoted string,
once (`RuleLabelArg`, `DuplicateRuleLabel`). Say the rule in plain words, not the formula. A
violation of a labelled rule opens with `「label」: `; `list --kind rule` lists it beside the
[conditions](#conditions); the rule's name does not change. `lint` reports an unlabelled rule
as the info `rule-unlabeled`.

### Forbidden states: `forbidden`

```rdra
forbidden(Order, status == cancelled)
forbidden(Order, status == delivered, refunded == true)   // only when both hold
forbidden(Stock, status == on_sale, stock < selling)
forbidden(Coupon, expired_at < now)
forbidden(Coupon, status == active).when(PastDeadline)    // adds PastDeadline's body
```

The conditions are AND-ed: the state is forbidden only when every one holds. A violation
names the rule (`Forbidden_Order_0`), the conditions, and the state. Columns that two use cases
change separately can combine in a reachable state; set correlated columns in one use case.
A `.when(Condition)` adds the condition's body to the list ([`.when(Condition)` on a
rule](#whencondition-on-a-rule)).

### Implications: `invariant`

```rdra
invariant(Order).when(status == delivered).then(delivered_at == present)
invariant(Order).when(status == delivered).when(refunded == false).then(refund_id == null)
invariant(Coupon).when(expired_at < now).then(status == expired)
invariant(Stock).when(status == on_sale).then(stock < selling)
```

An implication: whenever every `.when` guard holds, every `.then` requirement must hold. Each
side's clauses are AND-ed. A reachable state that meets the guards and breaks a requirement is
reported with both.

#### `.when(Condition)` on a rule

```rdra
condition PastDeadline "the deadline has passed"
holds(PastDeadline, Coupon.expires_at < now)
applies_to(PastDeadline, Expire)

invariant(Coupon).when(PastDeadline).then(status == expired).label("Past its deadline, a coupon is expired")
// the same rule as
invariant(Coupon).when(expires_at < now).then(status == expired)
```

A `.when(...)` of an `invariant`, or after a `forbidden`'s arguments, may name a condition. The
rule reads the condition's comparisons as if written there (more guards, or more conditions),
so one business rule stated as a condition both guards the use case it `applies_to` and names
the state the rule reads.

- Every rule kind takes it: entity-local or multi-entity (the body may name any of the rule's
  entities, which join as inline comparisons do), and quantifiers
  (`invariant(Order).when(Paid).none(Payment.status == pending)`). `.when(Cond)` and
  `.when(column == value)` mix on an invariant; a `forbidden` takes a condition only.
- The `holds` may come later in the file.
- The rule's name and `list --kind rule` row are the inline form's; `list` prints the
  contributed comparisons in the rule's text.
- The body is read for comparisons only: a body with `.has`, `.none`, `.along`, or `.role`, or
  one on an entity-local rule that compares another entity, is `RuleWhenConditionScope`, whose
  hint says what to write on the rule. A body-less condition is `WhenConditionWithoutBody`; a
  `.when(X)` where `X` is no condition is `RuleWhenArg`.
- A condition only a rule reads keeps `lint` `rdra-condition-no-buc` until it `applies_to` a use
  case of a BUC; it is not `condition-no-rdra-anchor`.

### Facts that always hold: `required`

```rdra
required(Account, active == true)
required(Order, status == paid, paid_at == present)
required(Coupon, expired_at < now)
```

Every reachable state of the entity meets every listed condition: an invariant with no guard.

### Mutual exclusion: `exclusive`

```rdra
exclusive(Document, approved == true, rejected == true)
exclusive(Order, cancelled_at == present, delivered_at == present)
exclusive(Stock, stock < reorder_threshold, stock > overstock_threshold)
```

No reachable state meets two or more of the conditions: pairwise `forbidden`s under one name.

### Cross-entity constraints

```rdra
forbidden(Order, Payment, Order.status == cancelled, Payment.amount > Order.total)
invariant(Order, Payment).when(Order.status == paid).then(Payment.status == captured)
invariant(Order, Payment).along(Order, Payment).when(Order.status == paid).then(Payment.status == captured)
```

The leading entity arguments are the rule's scope, over every combination of their present
rows; `check`, `states`, and `verify` check it. A rule of one entity without `.along` is that
entity's (`Forbidden_Order_0`); a rule of several, or with `.along`, is cross-entity
(`MultiForbidden_Order_0`, `MultiInv_Order_0`).

- With several entities a condition names `Entity.column`; a bare column is rejected
  (`CrossConstraintColumnNeedsEntity`). With one, bare columns are shorthand.
- Without `.along`, the rule holds for every pair of rows, linked or not. `.along(A, B, ...)`
  limits it to rows connected through the listed `relate` path, junctions of `.via` included
  (`.along(A, J, B)`). Each adjacent pair needs a binding `relate` (`N:1`, `1:N`, `1:1`), and the
  path must cover every scope entity, else `UnbindableScope`. A path entity outside the scope
  only links the ends. An unlinked `.optional()` owner is not linked.
- At one instance `check` sees one pair, so a rule broader than meant passes `check` and fails
  `verify`. When keys relate the entities, `lint` `multi-rule-unscoped` names the `.along` of the
  shortest key path. `.global()` says the rule is meant for every combination; with `.along` it
  is `GlobalWithAlong`, and with an argument `GlobalRequiresNoArguments`.
- `.lemma()` on a `forbidden` or `invariant` marks a fact that helps the proof of `verify`. `check`
  checks it; the proof lists it apart and uses it once proved; `verify` runs no cone of its own
  for it, but a cone of another selected rule that reads everything it reads checks it there,
  and a violation fails the run. A lemma no such cone reads that the proof leaves unproved,
  or that no proof tried (`--no-prove`, or no z3), is decided by nothing in `verify`: it
  prints `lemma <name>: not decided (...)`, and the run's result is `not decided`, never `ok`
  ([Proofs for any number of rows](./formal-verification.md#proofs-for-any-number-of-rows)).
  `.lemma()` takes no argument: with one it is `LemmaRequiresNoArguments`.

<a id="marks-in-a-lemma"></a>**Marks in a lemma.** A `.lemma()` rule can also read a row's
marks, which no other rule reads, so a fact the proof needs about a run in flight or a raised
event can be stated:

| Condition | Holds when |
|---|---|
| `E.in_run(UC)` | A step of the split use case `UC` is in progress on the row: its run mark ([Runs](./state-derivation.md#runs)) is not `none`. |
| `E.in_run(UC, k)` | The row's run of `UC` has done step `k` and not the next (`k` from 1 to the steps minus one). |
| `E.raised(Ev)` | The row's latch for `Ev` is set ([Triggers](./state-derivation.md#triggers)). |

```rdra
// Open sets a door ajar, then lights a sign; no light is off while a door is between the two.
forbidden(Light, Door, Light.state == off, Door.in_run(Open)).global().lemma()
invariant(Sign).when(Sign.raised(EvShut)).then(Sign.state == dark).lemma()
```

- A mark goes among a `forbidden`'s conditions or in an `invariant`'s `.when(...)` and
  `.then(...)`, and names its entity. Anywhere else, or in a rule without `.lemma()`, it is
  `MarkOutsideLemma`, so the meaning of every other rule stays as it was.
- A mark the lifecycle has no var for is the error `NoSuchMark`: a use case in one
  transaction, an entity no step before the last writes, a `k` past the last step but one, or
  an event the row keeps no latch for (only an uncounted `triggers` reads a latch). A `k` of 0
  is `MarkStepOutOfRange`.

**`after(UseCase).assert(...)`** checks the state each run of the use case leaves, instead of
every reachable state:

```rdra
// Pay captures through PaymentApi and marks the order through OrderApi: two transactions, one
// run. The assert reads that run's order and payment after the second.
after(Pay).assert(Order.status == paid, Payment.status == captured)
```

- A use case of k transaction groups is k steps run in order ([Runs](./state-derivation.md#runs)).
  The assertion is read once per run, after the last step, on the run's rows; the state between
  steps is not checked. Its name is `AfterAssert_<UseCase>_<i>`.
- A last step that changes nothing (every column it sets already holds that value) is not
  checked, as in TLA+, where `[][…]_vars` admits a stuttering step. When the last step only ever
  runs that way, the assertion was never evaluated and `Vacuous_AfterAssert_*` says so.
- An atom on an entity no step writes or binds reads the row that a guard of the use case
  joins to the run's rows: a `holds(...).along(...)` applied to the use case whose path runs
  from an entity the last step binds to the entity. The assertion holds when some row the path
  joins, after the run, satisfies it, as the guard holds when some joined row satisfies its
  body. An entity the step binds keeps its row; the path is read only for one it does not.

  ```rdra
  holds(AuthorSignedIn, AppSession.status == authenticated, AccessToken.status == valid)
    .along(Post, MemberAccount, AppSession, Grant, AccessToken)
  applies_to(AuthorSignedIn, PublishPost)

  // AppSession and AccessToken are read on the rows the path joins to the published post.
  after(PublishPost).assert(AppSession.status == authenticated, AccessToken.status == valid)
  ```

  `check --guards` then lists the guard as protecting the assertion. The path is read from the
  entity the step binds nearest the read entity. Two guards whose paths reach the entity
  through different keys are the error `AmbiguousAfterRead`, which names both paths. A guard
  of a split use case is on its first step, and the row is read after the last: a step
  between two steps of the run that changes the row fails the assertion.
- An atom on an entity no step binds and no guard path reaches reads every present row: the
  warning `UnboundAfterRead`. Write the entity in the use case, or join it in a guard's
  `.along`.
- An `after` on a use case that changes nothing is `AssertOnInertUseCase`.

### Temporal path properties

<!-- constrained-by ./formal-verification.md#temporal-properties-on-a-cone -->

```rdra
property PaidLeadsToShipped "paid eventually reaches shipped"
  leads_to(Order.status == paid, Order.status == shipped)

property EventuallyTerminal "order finishes"
  eventually((Order.status == delivered) or (Order.status == cancelled))

property NeverBoth "mutex"
  always(not ((Order.status == paid) and (Order.status == cancelled)))
```

`property <Id> ["Label"] <formula>` is checked by `verify` only, natively on its own cone, and
also by TLC under `--with-tlc` where TLA+ can state it. `check` and `states` evaluate no
property; a rule `check` must enforce is a `forbidden`, `invariant`, or `after` assertion.

| Form | TLA+ |
|---|---|
| `always(expr)` | `[](present => expr)` |
| `eventually(expr)` | `[](present => <>expr)` |
| `leads_to(p, q)` | `(present /\ p) ~> q` |
| `can_reach(expr)` | none: CTL `AG (present => E[present U (present /\ expr)])`, a comment |
| `stable(p)` | `[][(present /\ p) => (present' => p')]_vars` |
| `unchanged(E.col, ..).when(p)` | `[][(present /\ p) => (present' => col' = col)]_vars` |
| `precedes(p, q)` | `[](present /\ q => <P>_seen)`, a latch per instance |

- Atoms are `Entity.column == value` / `!=`, `in (...)` / `not in (...)`, or `<`, `>`, `<=`,
  `>=` over Int, Money, and Decimal columns and literals. Connectives are `and`, `or`, `not`
  (`/\`, `\/`, `~` are aliases).
- An expression, here or in `@check` and `@derived`, nests at most 256 levels: an `and`, `or`
  or `not` inside another is a level, so a chain of 257 comparisons joined by `and` is one
  too many, and so are 257 pairs of parentheses inside each other. Past that it is a syntax
  error. Use `in (...)` for a list of values.
- A formula ranges over the present rows of each entity, every combination unless `.along`
  limits it ([Scope](#scope-of-a-property-over-several-entities)).
- `present` is read where a property starts to speak of a row: all of `always`, the trigger
  of `eventually` and `leads_to`. Their goal is read on the row whether it is present or
  not, and a deleted row's columns read their base values ([Deleting a
  parent](#deleting-a-parent)). So deleting a row meets a goal its base values satisfy: with
  `pending` the `@default`, `leads_to(Order.status == paid, Order.status == pending)` holds
  where every paid order is eventually deleted. A goal the base values do not satisfy is
  never met by a deleted row: deleting a pending order breaks
  `leads_to(Order.status == pending, Order.status == paid)`. `can_reach` reads presence along
  the whole path, so a delete never finishes it. To keep a delete from meeting a goal, add
  [`.present()`](#goals-on-present-rows-present), or state the goal on a value other than the
  column's base value.
- With any `eventually` / `leads_to`, the exported Spec includes `WF_vars(Next)`: some step is
  taken while one can be, but none in particular, so another instance's loop meets it. Name the
  use cases a property relies on with [`.fair`](#fairness-fairusecase-).
- In TLA+, `after(UC).assert(...)` is its own `PROPERTY`, `[][(\A p : UC(p) => post')]_vars`, and
  each rule its own `INVARIANT` ([formal-verification.md](./formal-verification.md)).
- `Int`, `Money`, `Decimal`, `Date`, and `DateTime` columns something names are `0..5` variables
  (`null` added when nullable); `--int-range-max` changes the top. A column also takes the
  [constants](./state-derivation.md#constants-of-the-model) the model compares it with or writes to it, such as the 500 of `fee >= 500`. An Int
  literal below 0 or past 2147483647, or such an integer `@default` on a column a rule reads, is
  `IntLiteralOutOfBounds_<Entity>_<value>`: the model fails `check` and `verify` stops.

**Quantifier rules.** `invariant(Entity).when(conditions...).has(Related.col == val)` /
`.none(...)` is a to-many rule over present rows: `none` fails where the anchor's guard holds
and some related row matches. A `relate` links the related row through its owner; without one
it is independent. The related condition reads the related row, also of the anchor's own entity
(`invariant(Task).when(status == done).none(Task.status == open)` fails while one task is done
and another open). A one-entity `invariant` takes the related entity from the qualified
columns, the same as `invariant(Entity, Related)`. `.has(Related)` / `.none(Related)` read only
the link (`invariant(Order).when(status == closed).has(Invoice)`). `.none()` is
`QuantifierWithoutCondition`. Its name is `Quantifier_<Anchor>_<i>`. `check` and `states` run one
instance per entity, so use `--instance-count 2` or `verify` for rules that need two related
rows; to make a use case keep such a rule, put the same `.none` on a `holds` guard.

#### Counted quantifiers

```rdra
invariant(Member).at_most(3, Loan.status == open)               // at most three open loans
invariant(Claim).when(status == assessed).at_least(2, Estimate)  // two estimates or more
```

`.at_most(n, ...)`, `.at_least(n, ...)`, `.exactly(n, ...)` count the related rows linked as for
`.has` that match, per anchor row where the `.when` holds. A bare entity counts every linked
row. `.along` and `.role` work as on `.has`, and a `holds` body takes the same forms. Each rule
has one spelling:

| Written | Diagnostic | Write instead |
|---|---|---|
| `.at_least(0, ..)` | `QuantifierCountSpelling` | nothing: it always holds |
| `.at_least(1, ..)` | `QuantifierCountSpelling` | `.has(..)` |
| `.at_most(0, ..)`, `.exactly(0, ..)` | `QuantifierCountSpelling` | `.none(..)` |
| `n` not a whole number from 1 to 255 | `QuantifierCountInvalid` | a whole number |

- `.at_most(n)` can fail only with `n + 1` rows, so it needs `n + 1` slots. With fewer it is
  `Vacuous_<rule>`, naming `--instances Entity=k` ([Per-entity instance counts](./cli-reference.md#per-entity-instance-counts)).
- `.at_least(n)` and `.exactly(n)` with fewer than `n` slots fail wherever they apply, an
  artifact of the bound: the warning `CountAboveBound` names the same flag. In a `holds` body
  they hold nowhere, with the same warning, so the use case never runs.
- TLC counts with `Cardinality` (the module extends `FiniteSets`). The proof of `verify` unrolls up to 8
  rows: `.at_least(8, ..)`, and `.at_most(7, ..)` and `.exactly(7, ..)`, are the largest it
  proves. See
  [design/counting-rules.md](./design/counting-rules.md).

#### Totals: `sum` and `count`

```rdra
// An order holds the total of its lines.
required(Order, total == sum(OrderLine.amount))
// The seats taken are the active enrolments, and no course has more than its seats.
required(Course, seats_taken == count(Enrolment, status == active))
required(Course, count(Enrolment, status == active) <= capacity)
// Only an entry whose debits equal its credits is posted.
holds(Balanced, sum(Line.amount, Line.side == debit) == sum(Line.amount, Line.side == credit))
applies_to(Balanced, PostEntry)
```

`sum(Entity.column, conditions...)` adds up a number column of the related rows that match, and
`count(Entity, conditions...)` counts them. Each stands on a side of a comparison with a number column of the
row the rule is about, a whole number, or a second total over rows of the same entity.

- **Where.** In `required(E, ..)`, in `holds(C, ..)`, and in the `.then(..)` of an `invariant`. Anywhere else
  it is a syntax error.
- **Which rows.** The present rows a `relate` links to the row, as for `.has`. `.role(..)` names one of two
  keys, and `.along(..)` reaches rows further away ([Along a path](#along-a-path)).
  The conditions compare what those of `.has` do ([Rows a quantifier rule reads](#rows-a-quantifier-rule-reads));
  a bare column is one of the rows that are added up.
- **No rows.** Both are 0.
- **In a `holds` body** the total is that before the use case: a row the call creates is not in it. To limit
  what the call leaves, state the rule with `required` and leave room for the new row in the condition, or
  keep the total in a column, which the condition reads and the rule holds to the rows.
- **A path in a `holds` body.** As for `.has`, an entity between that the use case writes or reads is that one row.
  `holds(Empty, sum(Line.amount) == 0).along(Shop, Order, Line)` on a use case that adds a line to an order reads the
  lines of this order, not of every order of the shop. For a limit over the whole shop, keep the total in a
  column of the shop. In a rule the path reaches the lines of every order.
- **Which row a `holds` body is about.** The row its other conditions read. With a total alone, it is the one parent of the
  rows added up; where they have several, name it: `holds(Balanced, Entry, sum(..) == sum(..))`.
- **Numbers.** A total is the true one: `verify` takes it past the top of the `Int` range. A `@null` column is
  an error, since SQL's `SUM` leaves such a row out and returns null for no row.
- **A limit no run comes to.** `count(Enrolment) <= capacity` with a capacity of 30 cannot fail at two rows. Where no
  reachable state has the total at its limit, the rule is `Vacuous_<rule>`, which names `--instances` for more rows. With
  `==` there is no such warning.
- **A `Money` or `Decimal` total in a column.** `sum` adds such amounts up, but a step cannot add one to a column:
  `sets(AddLine, Order.total == Order.total + OrderLine.amount)` takes `Int` columns only
  ([Adding to a column](#adding-to-a-column)). Either hold the amounts as `Int` (yen, or cents), or compare the total once,
  in a condition of the use case that closes the order: `holds(AddsUp, sum(OrderLine.amount) == Order.total)`.
- **Names.** Neither word is reserved: a column may be named `count`.

`check`, `verify` and TLC decide a rule on a total at their counts of rows, and `verify` proves one for any number of
rows where it can. The proof follows how each call changes the total by the rows it writes, so these two forms are proved:

- a column that keeps the total, with each use case that adds, changes or removes a row writing the column too. A limit on
  the rows themselves, such as `count(Enrolment, status == active) <= capacity`, is then proved beside
  `seats == count(Enrolment, status == active)` and a condition `seats < capacity`;
- a limit that a condition on the same total keeps.

A call on [every matching row](#every-matching-row-in-one-call-each) changes a total by rows the proof does not add up,
so a limit on that total may stay `unproved`. `codegen` writes a condition with a total as one on a list of the rows
([A condition on a total](./codegen.md#a-condition-on-a-total)).

| Diagnostic | When |
|---|---|
| `TallyMisfit` | A column that is `@null` or no number, a total compared with another row's column, two totals over two entities, no key between the rows or several without a `.role(..)`, or a count beside a fixed number (write `.at_most(n, ..)`). |

#### Along a path

`.along(Anchor, .., Related)` after the quantifier counts the related rows,
and every entity between, that the hops' keys chain to the anchor's row. `.none` holds when no
chain reaches a match (no chain passes); `.has` when one does. The path runs from the anchor to
the counted entity, each once (else `QuantifierAlongShape`, which writes the shortest path); a
hop no key joins is `UnbindableScope`. A `.role` after the `.along` picks a hop's key; one after
the quantifier is not read.

```rdra
// Without the path no key joins Member and Loan, and the rule would count every loan.
invariant(Member).when(status == withdrawn).none(Loan.status == open).along(Member, Card, Loan)
```

#### Rows a quantifier rule reads

The `.when(...)` of a quantifier rule compares columns of the anchor only. The conditions in
`.has`, `.none`, `.at_most`, `.at_least` and `.exactly` compare the counted entity, the anchor,
and the entities `.along` names. Any other entity is `QuantifierConditionScope`. To limit a rule
by another child of the anchor, start it at that child:

```rdra
// Not `invariant(Order).when(Discount.status == on).at_most(1, Line)`
invariant(Discount).when(status == on).at_most(1, Line).along(Discount, Order, Line)
```

A quantifier in a `holds` body compares the counted entity, the entities the body compares
outside its quantifiers, and the ones its path has read by then; any other is
`UnbindableCondition`.

#### Scope of a property over several entities

<!-- constrained-by #cross-entity-constraints -->

```rdra
// Without .along, a captured payment beside another, unpaid order breaks it.
property CapturedPaid "a captured payment's order is paid"
  always((not (Payment.status == captured)) or (Order.status == paid)).along(Payment, Order)
```

A property whose atoms read several entities ranges over every combination of their rows.
`.along(A, B, ..)` limits it to rows the path's keys link (`.role` picks a hop's key), as on a
multi-entity `invariant`. The link joins the trigger, beside `present`:

| Form | TLA+ with `.along` |
|---|---|
| `always(x)` | `[](present /\ link => x)` |
| `eventually(x)` | `[](present /\ link => <>x)` |
| `leads_to(x, y)` | `(present /\ link /\ x) ~> y` |
| `stable(p)` | `[][present /\ link /\ p => (present' => p')]_vars` |
| `unchanged(cols).when(p)` | `[][present /\ link /\ p => (present' => cols' = cols)]_vars` |
| `precedes(p, q)` | the latch is set where `present /\ link /\ p`, and `[](present /\ link /\ q => <P>_seen)` |

`link` is each hop's owner link (`Payment_owner_Order[b0] = b1`). A path entity no atom reads only
links the ends. The path must cover every entity the atoms read, and each hop needs a key, else
`UnbindableScope` and the property is not checked. A counterexample names the linked rows.
`.global()` says every combination is meant (`GlobalWithAlong` with `.along`,
`GlobalRequiresNoArguments` with an argument); with neither and
keys relating the entities, `lint` `multi-rule-unscoped` warns. `.along` and `.global()` may come
before or after `.fair(...)`.

#### Order and stability: `stable`, `unchanged`, `precedes`

```rdra
property CancelledStaysCancelled
  stable(Order.status == cancelled)

property AmountKeptOnceApproved
  unchanged(Order.amount).when(Order.status in (approved, shipped))

property ShippedAfterPaid
  precedes(Order.paid == true, Order.status == shipped)
```

- `stable(p)`: once `p` holds for a present instance, every step into a state where it is still
  present keeps `p`. (`after(UC).assert` reads only that use case's steps; `stable` reads every
  step.)
- `unchanged(E.col, ..).when(p)`: a step from a state where the instance is present and `p`
  holds, into one where it is present, leaves each column as it is. Columns are `Entity.column`
  or a bare column one entity owns. Without `.when`, the columns never change while present.
  `.when(p)` comes directly after `unchanged(...)`. A logical `@derived` column is rejected;
  name the columns it reads. A column the lifecycle holds no value of (a `String` without
  `@null`, or an `Int`, `Money` or `Decimal` column without `@null` that nothing writes or
  compares as a number) is one no use case writes, so it never changes and `unchanged` of it
  holds. A column a `drives(..)` comparison reads is the exception: the `drives` moves its
  value, so naming it is `UnsupportedComparison`, as a comparison of it is. A key column a
  relate's `.key(..)` adopts reads the relate's owner: `unchanged(Case.handler_id)` breaks at a
  `relinks` step that moves the Case to another Handler.
- `precedes(p, q)`: where the instance is present and `q` holds, `p` holds now or held earlier,
  possibly in other columns or, with `.along`, other entities. A latch remembers `p`: in TLA+ the
  Boolean `<Property>_seen` per instance (per tuple with several binders), set in `Init` and by
  every action whose successor has the instance present with `p`.

Each is a safety property. `verify` decides it by BFS on its cone (`stable` and `unchanged` on
every edge, `precedes` on every state the latch can reach unset), and TLC checks it on the same
cone under `--with-tlc`. A violation prints the shortest trace to the breaking step or state,
with no loop. `export --kind tla` writes `stable` and `unchanged` as action properties (`Action
property <P> is violated` in TLC) and `precedes` as `[](...)` over the latch (`Invariant <P> is
violated`); a module declares the latch only where its `.cfg` checks the property. `.along`,
`.role`, and `.global()` scope them as the others; the link joins the trigger before the step
only, so a step that moves a key and breaks `p` still breaks the property. `.fair(...)` on them
is `FairOnSafetyProperty`.

#### Goals on present rows: `.present()`

```rdra
// Without .present(), dropping a held order meets the goal: its deleted row reads false.
property HeldReleased "a held order is released"
  leads_to(Order.held == true, Order.held == false).fair(Release).present()
```

`.present()` after an `eventually` or `leads_to` asks the goal for a present row: the goal is
met only where every row the property binds is present and the goal holds on it. Per binding:

| Form | TLA+ with `.present()` |
|---|---|
| `eventually(x).present()` | `[](present /\ link => <>(present /\ x))` |
| `leads_to(p, q).present()` | `(present /\ link /\ p) ~> (present /\ q)` |

`present` is the trigger's: `E_exists[b] = "present"` for each bound row `b`. The `.along`
link stays in the trigger only, as without `.present()`. A deleted slot is never reused, so
once a bound row is deleted before its goal, the goal stays unmet and the property fails.
Without `.present()` the goal reads a deleted row's base values ([Deleting a
parent](#deleting-a-parent)), and a goal those values satisfy is met by the delete; that stays
the default.

- `.present()` takes no arguments, is written once, and may come before or after `.fair`,
  `.along`, `.role`, and `.global()`.
- On `always`, `stable`, `unchanged`, `precedes`, or `can_reach` it is
  `PresentOnNonGoalProperty`: those speak only of present rows, and `can_reach` already asks
  for the row present along its path. With arguments, or written twice, it is
  `PresentRequiresNoArguments`.
- Where some use case deletes a row the property binds and the goal holds on that row's base
  values, the build prints the hint `GoalMetByDelete` (`info`, not a warning): the delete meets
  the goal. Add `.present()` if it should not; a `.present()` goal never gets the hint.
- The goal reads the presence the trigger reads, so the property's cone and its reduction
  are the same as without `.present()`. TLC checks the printed formula, so
  `verify --with-tlc` decides it on both engines.

#### Fairness: `.fair(UseCase, ...)`

```rdra
property GrantEnds "a granted application is registered or dismissed"
  leads_to(Application.status == granted, Application.status in (registered, dismissed)).fair(Register, Dismiss)
```

`.fair(...)` after an `eventually` or `leads_to` names the use cases the property assumes are not
starved. Each is weakly fair **per instance it acts on**: if its step on one application stays
enabled, it is eventually taken on that application. The property holds on every run that meets
the assumption. In TLA+ it is the implication:

```
Fair_GrantEnds ==
  /\ \A p0 \in Application_Ids : WF_vars(Register(p0))
  /\ \A p0 \in Application_Ids : WF_vars(Dismiss(p0))
GrantEnds == Fair_GrantEnds => (\A b0 \in Application_Ids : ...)
```

- The `\A` ranges over the rows the use case reads or creates under; a created row is bound
  inside (`WF_vars(\E p1 \in Patent_Ids : Register(p0, p1))`), so the next free slot moving on
  resets nothing. A split use case is fair on each action, later ones per run, so a started run
  is fair to finish.
- Per instance, not per use case: `WF_vars(\E p : Register(p))` would not promise each
  application finishes.
- Weak fairness only; there is no `SF` form. There is no model-wide switch: it would change
  every property's verdict and hide real liveness gaps.
- `Spec`, the `.cfg`, and properties without `.fair` are unchanged; `Spec /\ Fair_P` satisfies
  `P` exactly when `Spec` satisfies `Fair_P => P`.
- `.fair` keeps the property on its cone: `verify` checks it on the cone of what it reads and of
  the listed use cases; one whose verdict rests on `WF_vars(Next)` alone needs the whole model
  ([Temporal properties on a cone](./formal-verification.md#temporal-properties-on-a-cone)).
  `verify` prints `<Property> assumes weak fairness per instance on ...`.

#### Recoverability: `can_reach(...)`

```rdra
property OrderCanFinish "every order can still be delivered or cancelled"
  can_reach(Order.status in (delivered, cancelled))
```

`can_reach(expr)`: for each present instance, from every reachable state, some path, which may
move other instances, reaches a state where `expr` holds for it, with the instance present
throughout (deleting it does not finish it). This is CTL
`AG (present => E[present U (present /\ expr)])`. It takes
`.along`, `.role`, and `.global()`. An instance may still loop forever: an order that can be held
and resumed forever passes while it can also be delivered. It finds what the others miss: a
`Deadlock_*` needs a state with no way out, and `eventually` / `leads_to` need `.fair` and fail
when an actor may choose another branch forever.

TLC cannot check CTL, so `verify` decides it by BFS on its cone, within its bounds; `export
--kind tla` lists it in a comment that no `.cfg` names. A violation prints a shortest trace to a
state from which the goal is unreachable, then what the goal reads of the instance in the states
it is confined to:

```
error[OrderCanFinish]: property OrderCanFinish is violated: from the counterexample's last state no path reaches its goal for Order#1
  ...
  confined: from there Order#1 stays within 34 reachable states, where its goal never holds:
    status = pending
    status = on_hold
```

See [Recoverability on a cone](./formal-verification.md#recoverability-on-a-cone) and the
samples `can_reach_unmet.rdra` and `can_reach_met.rdra`.

**Property diagnostics.**

| Diagnostic | When |
|---|---|
| `FairOnSafetyProperty` | `.fair` on `always`, `stable`, `unchanged`, or `precedes`. |
| `FairOnReachProperty` | `.fair` on `can_reach`. |
| `PresentOnNonGoalProperty` | `.present()` on `always`, `stable`, `unchanged`, `precedes`, or `can_reach`. |
| `PresentRequiresNoArguments` | `.present(...)` with arguments, or a second `.present()`. |
| `GlobalRequiresNoArguments` | `.global(...)` with arguments, on a property or a rule. |
| `FairRequiresUseCases` | `.fair` with no argument, a non-use-case, a use case twice, or a second `.fair`. |
| `FairOnInertUseCase` | A listed use case changes nothing. |
| `UndefinedSymbol` | An undefined name. |
| `UnresolvedPropertyColumn` | An atom whose column no single entity owns (`Order.missing`, or a bare `status` two entities declare). |
| `UnknownChainMethod` | A method other than `.fair`, `.present`, `.along`, `.role`, `.global`, or a `.when` not directly after `unchanged(...)`. |
| `InvalidTemporalProperty` | A column of `unchanged(...)` that is not a column. |
| `DuplicateProperty` | Two properties with one id. |

### Refinement between two models: `refines`

A model can state that it refines another one (#683): it is the protocol a use case of the
other model runs as several steps. `refines(...)` names the other model and maps its names to
this model's:

```rdra
entity Order "Order" {
  id: Int @pk
  status: Enum(draft, placed) @default(draft)
  request: Enum(idle, waiting) @default(idle) @end(idle)
}

usecase Open "Open an order"
usecase SendPlace "Send the place request"
usecase RecvPlaceAck "Receive the acknowledgement"

creates(Open, Order)
updates(SendPlace, Order)
updates(RecvPlaceAck, Order)

condition Drafted "The order is a draft"
holds(Drafted, Order.status == draft)
applies_to(Drafted, SendPlace)

transitions(SendPlace, Order.request, idle -> waiting)
transitions(RecvPlaceAck, Order.request, waiting -> idle)
transitions(RecvPlaceAck, Order.status, draft -> placed)

refines("order.rdra")
  .maps(Order, Order)
  .maps(Order.status, Order.status)
  .maps(Open, Open)
  .maps(RecvPlaceAck, Place)
  .stutter(SendPlace)
  .variant(Order.request == idle)
```

- The argument is the refined model: a `.rdra` file or a directory, as a command's input, relative
  to the directory of the file that holds the block. A model has at most one `refines`
  (`RefinesTwice`).
- `.maps(low, high)` names this model's side first. An entity maps to an entity (the rows of the
  refined model's entity are read from this one's, slot for slot), a column `Entity.column` to
  a column of the entity its entity maps to, and a use case to a use case: each step of the
  first is a step of the second.
- `.stutter(UseCase, ...)` lists use cases whose steps leave the refined model's state as it
  was.
- `.variant(cond, ...)`, at most once, declares a variant: a measure the stutters must lower,
  so that they cannot run forever. Each condition is a comparison of a column of one entity of
  this model, as a predicate's argument (`Order.request == idle`, `Order.request in (idle)`);
  the variant is the number of present rows that meet it, summed over the conditions. Above,
  `SendPlace` takes an order's one request out, so the orders with no request out fall by
  one. A name, a mark, a comparison of two entities' columns, or a second `.variant` is
  `RefinesMapForm`.
- `.invariant(r, ...)`, optionally followed by `.when(g, ...)`, declares a condition of an
  invariant of this model, read as the rule `invariant(E).when(g...).then(r...)` is: every
  present row of the entity they read that meets every `g` meets every `r`. Each argument is a
  comparison of a column of that one entity. A block may give several; the invariant is all of
  them. With it, `refines` proves the invariant inductive and checks the refinement action by
  action on its states, with z3 for any number of rows, instead of on a search
  ([refinement.md](./theory/refinement.md#the-implementation)). For the model above,
  `.invariant(Order.status == draft).when(Order.request == waiting)`: an order waits only to
  be placed. A name, a mark, two entities, or a `.when` that does not follow an `.invariant`
  is `RefinesMapForm`.
- This model's names are resolved when it is read: an unknown one is `UndefinedSymbol` or
  `UnknownColumn`, and a name mapped twice `RefinesMappedTwice`. The other model's names are
  resolved by [`rdra-ish refines`](./cli-reference.md#refines), which reports a missing one
  (`RefinesUnknownName`), an entity, a state column or a use case with a step left unmapped
  (`RefinesUnmapped`), and two mapped columns of different values or defaults
  (`RefinesDomainMismatch`). Keys need no map: a key of the refined model reads the key between
  the entities its two ends map from. Columns this model adds, and its entities nothing maps,
  are not part of the refined model's state.

`check` decides this model's own rules; the block does not change them. `verify` decides them
too, but leaves to the refinement a rule or property of this model that is one of the refined
model's written with the mapped names, when the refinement holds at its bounds and the refined
model's check holds there ([Checks left to a refinement](./cli-reference.md#checks-left-to-a-refinement)).
`rdra-ish refines` checks the refinement itself: that every initial state maps to an initial
state of the refined model, and every reachable step to a step of the use case it maps to, or,
for a stutter, to no change ([refinement.md](./theory/refinement.md#the-implementation)). It
then reports the refined model's state rules and `after` assertions that hold there as
holding of this model read through the map, at the same bounds. With a `.variant(...)`, it
also checks that every stutter step lowers the variant, and reports the refined model's
`eventually` and `leads_to` properties that hold there under `WF_vars(Next)` as holding of this
model read through the map ([the liveness
transfer](./theory/refinement.md#the-implementation)). Its other temporal properties and its
`can_reach` goals are not carried over. The other model's propositions
(`drives`), split use cases, events, and `now` are not mapped yet (`RefinesUnsupported`).

### A protocol layer written as a delta: `overlays`

<!-- derived-from ./design/layered-lifecycles.md#milestone-1-the-overlay -->
<!-- constrained-by #refinement-between-two-models-refines -->

A protocol layer (HTTP, an OIDC redirect) changes how an app model's use cases run, not what
the app is. `overlays(...)` writes the layer as a delta over the app model (#724,
[the design note](./design/layered-lifecycles.md)): the file holds only what the layer adds, and
the tool reads the app model beside it, builds the whole lower model `L = H ⊕ delta` from the
two, and checks `L` against `H` as [`refines`](#refinement-between-two-models-refines) does.

```rdra
entity Post "Post" {
  req: Enum(idle, sent) @default(idle) @end(idle)
}

usecase SendPublish "Client sends POST /publish with the bearer token"
usecase HandlePublish "Server checks the token and publishes"
usecase RejectPublish "Server answers 401"

contains(BucApp, SendPublish)
contains(BucApp, HandlePublish)
contains(BucApp, RejectPublish)

updates(SendPublish, Post)
updates(RejectPublish, Post)

transitions(SendPublish, Post.req, idle -> sent)
transitions(HandlePublish, Post.req, sent -> idle)
transitions(RejectPublish, Post.req, sent -> idle)

applies_to(AuthorIn, SendPublish)
applies_to(AuthorIn, HandlePublish)
applies_to(AuthorOut, RejectPublish)

overlays("app.rdra")
  .implements(Publish).by(SendPublish, HandlePublish, RejectPublish).commit(HandlePublish)
```

`app.rdra` declares `Post`, `Publish` and the conditions `AuthorIn` and `AuthorOut`; the overlay
names them without declaring them again.

- The argument is the app model: a `.rdra` file or a directory, relative to the directory of the
  file that holds the block, as for `refines`. A model has at most one of `refines` and
  `overlays` (`RefinesTwice`). The app model is a whole model: it is not itself an overlay in
  this version.
- An entity with the name of an entity of the app model adds columns to it (`Post.req` above);
  it declares only the new ones, and a column the app model has is `OverlayRedeclared`. Its other
  clauses (a description, `table`, `rows`, `@per(...)`, the metadata groups) are the app model's:
  the extension would drop them, so one is `OverlayExtension`. An entity with a new name is a new
  entity of the layer.
- Use cases, conditions, guards and effects are written as in any model, and may name anything
  the app model declares, by its id or through an alias of the app model's own modules
  (`ps.Publish`, or `P` for `import posts.{Post as P}`), which is read for what it stands for.
  A layer's effects are on what the layer adds: `transitions`, `chooses`,
  `sets`, `drives`, `creates`, `deletes`, `links`, `relinks` and `unlinks` of a column or an
  entity of the app model are the app model's own (`OverlayEffect`); `updates` and `reads` of
  one are allowed.
- `.implements(U).by(S, ...).commit(C)`, any number of times, says that the app model's use case
  `U` runs here as the steps `S, ...` of the layer, and that `C`, one of them, is the one that
  commits it. `U` is a use case of the app model (`OverlayUnknownUpper`) and each step one of
  this file's (`OverlayStep`); `C` is among the steps, no step belongs to two `.implements`, and
  `U` is implemented once (`OverlayForm`).
- `.variant(...)`, `.invariant(...)` and `.when(...)` are as in `refines`.
- A request may be an entity of the layer with a mandatory N:1 key to a row of the app model, which
  a step creates: a row then has as many requests in flight as the steps sent, and a retry or a
  duplicate is another row. The commit step binds the request and, through the key, its row.
- `.retries(n)`, after `.commit(C)`, with `n` from 0 to 8, bounds such requests to `n + 1` per row
  ([the design note](./design/layered-lifecycles.md#milestone-2-requests-and-bounded-retry)).
  The request is the one entity of the layer that a step of `.by(...)` other than `C` creates,
  and its row an entity of the app model that `U` updates and the request has a mandatory N:1 key
  to. The lower model gains a column of that entity, `<u>_tries: Enum(t0, ..., t{n+1})
  @default(t0)` (`pay_tries` for `Pay`), which each step that creates the request moves up one,
  so a row at `t{n+1}` sends no more, and which `C` sets back to `t0`. Unless the block writes
  a `.variant(...)`, it also gains a variant: the tries left on each row, weighted, plus each
  row by how far the values of the layer's `Enum` columns are from the end of the arms the block's
  stutters write, the stutters of an `.implements` without `.retries` included. `rdra-ish refines` checks it on
  every stutter step as it checks a written one, and with it transfers the app model's
  `eventually` and `leads_to` properties. The bound caps the requests sent, not those lost. A row
  needs `n + 1` rows of the request to send all its tries: give the request that many slots per
  row (`--instances PayRequest=3`), or the counter's last values are unreached.

  ```rdra
  overlays("refines_order.rdra")
    .implements(Pay).by(SendPay, TimeoutPay, HandlePay, ReplayPay).commit(HandlePay).retries(2)
  ```
- The app model may have modules and imports, and so may the layer's files. A file with an
  `import` sees the names it imports and its own, as in any model; between the two halves it sees
  the other half's: the layer's files see every declaration of the app model, and the app model's
  files see every declaration of the layer, which is how the commit step that replaces `U`
  reaches the app model's files. The app model's files do not see each other's names any more
  than before.

The lower model has every declaration of the app model, with its own source, so a diagnostic
about one points at the app model's file, and the layer's, which point at the layer's. `U` is
replaced by its commit step: `usecase U` and the `applies_to` guards of `U` and `after(U)` go
(`C` inherits none of `U`'s guards, so the layer says its own, as `AuthorIn` on `HandlePublish`
above); every other use of `U` in the app model, its effects and `contains` among them, now names
`C`, so that `C` does what `U` did. The layer cannot name `U`: it names `C` (`OverlayHidden`), and
`invokes`, `triggers` and `raises` of an implemented `U` are not in this version
(`OverlayUnsupported`). The app model's own `refines(...)` block is not part of the lower model.

The mapping is derived: each entity of the app model and each column that has a state variable
there maps to the one of the same name, `C` maps to `U`, every other step of the layer is a
stutter, and every use case of the app model the layer does not implement maps to itself, or to
a stutter if the app model never takes a step of it. [`rdra-ish refines
--print-elaborated`](./cli-reference.md#refines) writes the lower model and the whole mapping out
as plain `.rdra`, which gives the same verdict as the layer when run beside the app model.

`rdra-ish refines` holds a layer to two more things, since a refinement of a model that never
moves holds of nothing: a commit step that no step of the search takes is `RefinesNeverRuns`, and
a reached state that no step leaves, whose image the app model can still move, is `RefinesStuck`
(the deadlock condition of the [liveness transfer](./theory/refinement.md#the-implementation)).
Both are read on a complete search only: a search that stops at `--max-states`
may not have reached a commit step, and a state it did not expand has no step
leaving it, so neither is reported then, and the run says the search stopped. `check` and
`verify` load the lower model as any model, and `verify` leaves to the refinement the checks it
transfers.

| Diagnostic | Meaning |
|---|---|
| `OverlayForm` | A malformed `.implements`, `.by`, `.commit` or `.retries`: one missing, one that follows nothing, a commit that is not a step, a step listed twice or in two `.implements`, a use case implemented twice, a name that is not a use case, or a `.retries` given twice or with no number from 0 to 8. |
| `OverlayRetry` | `.retries(n)` with no request to count: no step other than the commit creates an entity of the layer, steps create two, the request has no mandatory N:1 key to one entity of the app model, the implemented use case does not update that entity (one that creates its row is not in this version), or the entity has a column of the counter's name. |
| `OverlayUpper` | The app model the block names is not a readable `.rdra` file or directory. |
| `OverlayUnknownUpper` | `.implements(U)` names no use case of the app model. |
| `OverlayStep` | A step is a use case of the app model. |
| `OverlayHidden` | The layer names a use case it implements. |
| `OverlayRedeclared` | The layer declares a column of an app entity again. |
| `OverlayExtension` | An entity of the layer with the name of an app entity carries a clause other than its columns. |
| `OverlayEffect` | A step writes a column or the rows of an entity of the app model. |
| `OverlayUnsupported` | An implemented use case that the app model invokes, raises or is triggered by, or marks with `in_run`; one that several files of the app model declare; an app model that is itself an overlay; a key column added to an app entity. |
| `RefinesNeverRuns` | `rdra-ish refines`: a commit step that never runs at these bounds (on a complete search) |
| `RefinesStuck` | `rdra-ish refines`: a reached state no step leaves, where the app model can move (on a complete search) |

### Comparison expressions in constraints

`forbidden`, `required`, `exclusive`, multi-entity rules, `invariant`'s `.when` / `.then` /
`.has` / `.none`, `holds`, `after(...).assert(...)`, `@check`, `@derived`, and `property` take
comparison expressions as conditions.

#### Syntax

```
col op rhs
col in (v, ...)
col not in (v, ...)
```

- `col` is a bare column, or `Entity.column` in a cross-entity rule.
- `op` is `<`, `>`, `<=`, `>=`, `==`, or `!=`.
- `rhs` is a value of `col`'s type (with `==` / `!=`: `status == paid`, `active == false`,
  `paid_at == null`), a column (`stock >= selling`, `Payment.amount >= Order.total`), an integer
  literal (`quantity >= 0`), or `now` (`expired_at < now`). `col`'s type decides what a bare
  `rhs` is ([Bare identifiers](#bare-identifiers)).

#### Set membership: `in` and `not in`

```rdra
forbidden(Order, status in (paid, shipped), refund_id == present)
invariant(Order).when(status not in (draft, cancelled)).then(submitted_at == present)
holds(Open, Order.status in (draft, submitted))
required(Ticket, priority in (1, 2, 3))
```

`col in (a, b)` is `col == a or col == b`; `col not in (a, b)` is `col != a and col != b`. Every
construct that takes a comparison takes it, except `sets` and `drives` (`EffectMembership`). A
set of every value of the column is true (its `not in` false) when the system is built:
`.none(Child.status in (<every value>))` means "no child row" and pulls no column into a cone;
`.none(Child)` says it without listing values. `in` is a keyword only between a left-hand column
and `(`, so a column may be named `in`. TLA+ writes `Order_status[b0] \in {"paid", "shipped"}`
and `\notin`; `list`, the sequence diagram, and violations print the set as written, with value
labels where they print labels for `==`.

| Rule | Diagnostic |
|---|---|
| The column is `Enum`, variation, `Bool`, or `@null`, or `Int` / `Money` / `Decimal` with integer literals. | `SetColumnNotEnumerable` |
| Each value is a value of the column's type, read as a bare `==` right-hand side; a column is no value. The error lists the values. | `SetValueNotAValue` |
| Each value appears once. | `DuplicateSetValue` |
| The list has at least one value. | parse error |

#### Type rules

| Operator | Column types |
|---|---|
| `<`, `>`, `<=`, `>=` | `Int`, `Money`, `Decimal`, `Date`, `DateTime` |
| `==`, `!=` | every type |
| `in`, `not in` | `Enum`, variation, `Bool`, `@null`; `Int`, `Money`, `Decimal` with integer literals |

Two columns compare within one category (numeric with numeric, temporal with temporal). Two
`Enum`, variation, or `Bool` columns compare with `==` / `!=` when they have one set of values
(`status != Order.previous`). `now` needs a `Date` or `DateTime` column. Otherwise:
`ComparisonTypeMismatch`, `ComparisonOpNotOrdered`, `ComparisonNowRequiresTemporal`, or, in the
lifecycle, `UnsupportedComparison`.

#### Null

A `@null` column holds `null` as one of its values, whatever its type. A row created with no
value and no `@default` for it starts at `null`, as the SQL row does. This holds for `Enum` and
`Bool` too: `color: Enum(red, blue) @null` starts at `null`, not `red`; `active: Bool @null` at
`null`, not `false`. `states` lists `null` among the column's values (`color[null|red|blue]`).
On a lifecycle column the null is no state of the state model.

A comparison is true or false, never unknown:

- A null column meets no comparison with a value, a column, or `now`: `qty >= 1`, `qty == 3`,
  `qty < Order.limit`, `color == red`, `active == false` are false. It meets every `!=`: `qty !=
  3`, `color != red` are true.
- Two null columns are not equal: `qty == lim` and `color == Item.shade` are false, `qty != lim`
  true, as in SQL. A nullable and a non-null column of one set of values compare by value.
- `col == null` and `col == present` ask about null itself. `col in (...)` is the `or` of its
  equalities: `color in (red, blue)` is false and `not in` true while null; `color in (red,
  null)` holds there.
- Every rule form reads comparisons this way: `forbidden`, `required`, `exclusive`, `invariant`
  (`.when`, `.then`, `.has`, `.none`), `holds`, `after(...).assert(...)`, `property`, `@check`.
  So `required(Item, qty >= 0)` fails on a null `qty`, `forbidden(Item, status == done, qty <
  1)` does not fire on it, and `qty: Int @null @check(qty >= 1)` fails while `qty` is null, at
  creation too. A rule that admits null says so: `@check(qty == null or qty >= 1)`.
- A logical `@derived` column is a value, not a rule: `bulk: Bool @derived(qty >= 3)` is neither
  `true` nor `false` while `qty` is null (`bulk == null` holds). `warm: Bool @null @derived(color
  == red)` is null while `color` is. One that reads another derived column is null while that
  one is: with `bulk` above, `big: Bool @null @derived(bulk == true)` is null while `qty` is.
  An arithmetic one is null while an operand is.
- A unique set reads null the same way: two null rows do not agree, so neither breaks
  `Unique_<Entity>_<columns>` ([Unique column sets](./state-derivation.md#unique-column-sets)).
- `sets(UC, E.col == null)` writes null. `@default(null)` is no value of an `Enum` or `Bool`.

The truth table below is computed by a test (`lifecycle/tests/null_table.rs`) through the
builder and the evaluator, so it is what `check`, `verify`, and the codegen conditions read.
`x` and `y` are `Int @null` and both null, `k` is an `Int` holding 3. An `Enum`, `Bool`, or
`Date` column reads null the same way, and so does `now` in place of a literal. A row names
the operands `l`, `r` of `l op r`; a cell is whether `l op r` holds / whether `not (l op r)`
holds.

<!-- null-truth-table:begin -->
| Operands | `==` | `!=` | `<` | `<=` | `>` | `>=` |
|---|---|---|---|---|---|---|
| `x`, `3` | false / true | true / false | false / true | false / true | false / true | false / true |
| `x`, `k` | false / true | true / false | false / true | false / true | false / true | false / true |
| `k`, `x` | false / true | true / false | false / true | false / true | false / true | false / true |
| `x`, `y` | false / true | true / false | false / true | false / true | false / true | false / true |

| Comparison | Holds / `not` holds |
|---|---|
| `x == null` | true / false |
| `x != null` | false / true |
| `x in (1, 3)` | false / true |
| `x not in (1, 3)` | true / false |
<!-- null-truth-table:end -->

Read the table this way:

- A null meets no `==`, `<`, `<=`, `>`, `>=`, with a value or with a column, and meets every
  `!=`. Two null columns are not equal, and so they differ.
- `not` flips the two-valued result, so `not (x < 3)` holds while `x` is null, and `x >= 3`
  does not. An ordering and its negation's rewrite differ exactly on null. `not (x == 3)` is
  `x != 3`, null included.
- A logical `@derived` column is the one exception: it reads the comparison as SQL does, so
  it is null while an operand is null, under `not` too.

A comparison of a column with itself (`OrgUnit.structure_id == OrgUnit.structure_id`), by any
operator, is `UnsupportedComparison`: both sides are read on one row, so it never compares two
rows, nor a value with the one before a step. To ask whether a `@null` column is set, write
`== present`.

The lint warning `negated-order-admits-null` (shown by `check`, `lint`, and the editor) flags
a `not` over `<`, `<=`, `>`, or `>=` with a nullable column, in a `@check` or a `property`
(the forms that take `not`), unless the same expression names the column's null (`qty ==
null or ...`, `qty == present and ...`). Write the ordering itself (`qty >= 1`) to leave null
out, or `qty == null or qty >= 1` to admit it. A `!=` or `not in` on a nullable column is not
flagged: it holds on null in every rule, and the models that use it mean that (a `forbidden`
that fires while the column is unset).

#### Semantics and interaction with `sets`

A comparison is evaluated on its columns' values: numeric and date columns it names are `0..5`
variables, and `now` is a clock that ticks to 5. `sets(UC, Entity.col == N)` changes the values.
A comparison no `drives` names is no variable: `forbidden(Stock, stock < selling)` is violated in
any reachable state where `stock` is below `selling`, in `states`, `check`, and `verify` alike.
To say a use case makes it true or false without modeling the values, use
[`drives`](#driving-comparison-propositions-with-drives).

### Bare identifiers

A bare right-hand side `x` of `col == x` or `col != x`, and each value of `col in (x, y)`, is
read by the left-hand column's type, in every construct that takes a comparison (`sets`
included):

| Left-hand column | A bare `x` is |
|---|---|
| `Enum`, variation, or `Bool` | a value of the column (`null` and `present` too when `@null`); any other `x` is an error, even when a column is named `x` |
| any other `@null` column | `null` or `present`; any other `x` is a column |
| any other column | a column |

So `status == paid` is the value `paid` even beside a column `paid`; values need to be unique
only within their column. Comparing two `Enum`, variation, or `Bool` columns qualifies the right
side; bare, it is `ComparisonRhsNotAValue`:

```
'previous' is not a value of column 'status' (pending, paid, cancelled), and a bare right-hand side of 'status' is a value
  hint: write `Order.previous` to compare columns
```

`transitions` endpoints and `@default(v)` take values only. A value of an `Enum` or variation is a
bare token; a quoted string is free text ([metadata clauses](#metadata-clause-values)).
`chooses(Pay, Order.kind, "a")` and `@default("open")` on an `Enum` or variation column are
`QuotedValue`, whose hint gives the bare spelling. In comparisons, `in` lists, `transitions`
endpoints, and `Enum(...)` / `variation` declarations a quoted value is a syntax error.
`@default("4")` on an `Int`, or a quoted `String` default, stays as written. `now` is a keyword
on the right of a comparison whose column is a `Date` or `DateTime`; it never names a column.

---

## Limitations

### Unsupported or limited

| Topic | Limitation |
|---|---|
| `relate(..., N:M)` without `.via`, `relate(A, A, N:M)`, `.via` equal to an end | Errors (`NMRelation`, `SelfNMRelation`, `ViaMustBeDistinct`); use a distinct junction. |
| AsyncAPI | Event causality only; protocols, servers, and payload schemas are not inferred. |
| OpenAPI | Unknown `auth` schemes become `apiKey` with `x-rdra-ish-auth-scheme`; `requires_permission` is an extension, not `security`. |
| `.on_delete(cascade \| set_null \| set_default)`, `.on_update` | Not run by the lifecycle; see [Deleting a parent](#deleting-a-parent). |

### Removed kinds

These kinds had no review output. A model that uses one fails to load with the replacement:

| Removed | Use instead |
|---|---|
| `usagescene` | `timer` for a schedule; `medium` / `.by(...)` for context. |
| `timing` | `timer`, connected with `triggers(Timer, UseCase)`; `belongs(...).when(...)` is gone. |
| `uses` | Events: `raises(ExtSystem, Event)` inbound, `triggers(Event, ExtSystem)` outbound. |
| `location` | Gone with `belongs(...).where(...)`; use `medium` / `.by(...)`. |
| `state` | Delete it. States are the values of the `Enum` column `transitions` names; each is `{Entity}_{value}` (`state__{Entity}_{value}` in diagrams; `{Entity}_{column}_{value}` with [several lifecycle columns](#several-lifecycle-columns-on-one-entity)). |
| `concept`, `domain_object`, `aggregate`, `value_object` / `valueobject`, `maps_to` | `entity` for persistent structure, `dto` for payloads. |

A top-level `when(...)` rule was removed too. `when(Entity, conditions...).none(...)` and
`when(Entity.col == val).none(...)` fail with the rewrite, `invariant(Entity).when(...).none(...)`,
the entity being the leading argument or that of the first qualified column, the rest of the
chain kept.

### Deprecated and removed forms

A form leaves the language in two stages:

1. **Deprecated** in a minor release. The model loads: the parser rewrites the form, and the
   `DeprecatedSyntax` warning names the rewritten line, the version that deprecated it, and the
   version that removes it. Commands still succeed; `lint` lists it as `deprecated-syntax`;
   `check --deny-deprecated` makes it an error; `fmt --write` rewrites it.
2. **Removed** no earlier than the next major release. The model fails to load, with the
   rewritten line.

`LEGACY_FORMS` in `crates/rdra-ish-syntax/src/removed.rs` lists these forms with their status
and versions. No form is deprecated now. The forms below were removed before or in 1.0.0,
without a deprecated stage; each load error gives the rewritten line.

**A rule names its entities first** (1.0.0). `forbidden`, `required`, and `exclusive` whose first
argument is a condition, and `invariant()` with no entity, are removed. The error puts the
entities the conditions name in front, those of each `.when` before those of each `.then`:
``write `forbidden(Order, Ticket, Order.status == paid, Ticket.status == pending)` ``. A rule over
several entities keeps its name. `scripts/migrate-syntax-v3.py` rewrites these.

| Removed | Use instead |
|---|---|
| `forbidden(A.col == v, B.col == w)`; `required` / `exclusive` alike | `forbidden(A, B, A.col == v, B.col == w)`; `forbidden(A, A.col == v)` for one entity |
| `invariant().when(A.col == v).then(B.col == w)` | `invariant(A, B).when(...).then(...)`; `invariant(A).when(...).none(...)` for a quantifier |

**A column is `Entity.column`** (1.0.0). `scripts/migrate-syntax-v3.py <workspace>` rewrites these
in place and is safe to run twice.

| Removed | Use instead |
|---|---|
| `sets(UseCase, Entity, column == value)`, `sets(UseCase, Entity, column == Source.column)` | `sets(UseCase, Entity.column == value)`, `sets(UseCase, Entity.column == Source.column)`; a `.by(...)` after a copy becomes `.role(...)` |
| `drives(UseCase, Entity, column op rhs, true \| false)` | `drives(UseCase, Entity.column op rhs, true \| false)` |
| `sets(UseCase, Entity, column op rhs, true \| false)` | [`drives`](#driving-comparison-propositions-with-drives)`(UseCase, Entity.column op rhs, true \| false)` |

**`.by` that picks a key is `.role`** (1.0.0); `belongs(Buc, Business).by(Medium)` keeps `.by`.
`scripts/migrate-syntax-v3.py` rewrites it.

| Removed | Use instead |
|---|---|
| `holds(Cond, ...).by(role)`, `.has(...).by(role)`, `.none(...).by(role)`, `.along(...).by(role)`, `sets(UC, E.col == F.col).by(role)` | the same with `.role(role)` |

**One form per predicate** (0.4.0). `scripts/migrate-syntax-v2.py <workspace>` rewrites these in
place and is safe to run twice.

| Removed | Use instead |
|---|---|
| `transitions(Entity.column, UseCase, from -> to)` | `transitions(UseCase, Entity.column, from -> to)` |
| `maps_field(Field, Entity, "column")`, `maps_field(Field, Entity, column)`, `maps_field(Field, Entity, Entity.column)` | `maps_field(Field, Entity.column)` |
| `acceptance criteria "..."`, `acceptance "..."` | `acceptance_criteria "..."` |
| `writes(UseCase \| Api, Entity)` | `updates`, or `creates` / `deletes`; the CRUD matrix shows `U` where it showed `W` |

---

## See also

- [cli-reference.md](./cli-reference.md): what each command does.
- [state-derivation.md](./state-derivation.md): how reachable states are explored, how predicates
  become actions and guards, and every finding name.
- [formal-verification.md](./formal-verification.md): `verify` and the TLA+ export.
