# Use cases, flows, and screens

Use these views for what happens inside a BUC.

```sh
rdra-ish diagram src/ --kind robustness --buc BucOrder --format mermaid
rdra-ish diagram src/ --kind sequence --usecase PlaceOrder --format mermaid
rdra-ish diagram src/ --kind usecase --actor Customer --format mermaid
rdra-ish diagram src/ --kind flow --buc BucOrder --format mermaid
rdra-ish diagram src/ --kind screen --buc BucOrder --format mermaid
rdra-ish diagram src/ --kind sequence --event EvPaymentAuthorized --format mermaid
```

`usecase` and `robustness` take one scope: `--buc`, `--event`, `--usecase` (repeatable),
`--actor` (the use cases the actor performs), or `--entity` (the use cases that read or
write it).

## Robustness (`robustness`)

The main structural view of a BUC.

- Nodes: actors; boundaries (`screen`, `extsystem`, `timer`); controls (`api`, or the
  `usecase` when it invokes no API); `entity`.
- Edges follow one grammar: `actor --> screen`, then `screen -->|<use case label>| control`,
  then `control -->|CRUD| entity`. The screen edge's label names the use case; `CRUD` is the
  control's operation letters.
- Dotted edges carry events and timers: `control -.->|<event>| control`, the same to or
  from an `extsystem`, and an unlabelled `timer -.-> control` for `triggers`.
- No edge runs from an actor to a control or from a boundary to an entity. A use case with
  no screen has no incoming screen edge, and its actor is not drawn.

## Sequence (`sequence`)

- Takes exactly one `--usecase`, `--buc` for the BUC's use cases one after another, or
  `--event` for an event chain in order ([Event chains](#event-chains---event)).
- Participants: the starter (actor, external system, timer, or triggering use case), the
  screens, the controls, the entities, and the systems an event reaches.
- Screens: a use case with `navigates(A, B).via(UC)` edges walks them, one `A ->> B`
  message per edge, from the screen no edge enters. At each screen the walk takes the first
  declared edge it has not taken. The first screen the use case `displays` calls the
  control on its last visit; the edges after that follow the `done` reply. Edges off the
  walk, such as a branch, sit in `opt other navigation`. Without `navigates`, the screen is
  the first one the use case displays.
- `alt <guards>` holds the work. The guards are the conditions with a `holds` body applied
  to the use case and the `from` states of each moved column. `else guard fails` replies
  `rejected`.
- Each write names the operation, the move (`status A -> B`), the `sets` values, and each
  re-chosen column (`chooses`) as `col in (A, B)`. Arms to several states are an `alt` after
  the write, one branch per arm. An arm's or value's `.when(Cond)` shows in `[...]`.
- `Note over` names a transaction. A use case that `check` splits into transactions
  (`<UC>_1`, `<UC>_2`, ...) draws them in that order, each under `Note over <control>:
  transaction <i> of <UC> (<i> of <k>)`. Other use cases can run between two of them. The
  `alt` is a guard or a choice of arms, never one transaction or the other.
- A raised event is one `-)` message to the control it triggers.

## UC複合図 (`usecase`)

- Layers: actors and external systems in システム価値, use cases with their screens and
  events in システム境界, timers in システム外部環境, entities, conditions, and states in
  システム.
- Edges: `performs`, `displays`, `shows`, CRUD, `raises` / `triggers`, `-.->|applies_to|`
  from a condition, `-.->|when|` from a condition that guards an arm or `chooses` value of
  the use case, and `transitions <Entity>.<column> <from>-><to>` to the state entered.
- An API's CRUD is drawn from the use case that invokes it, with
  `%% derived <uc> -> <entity> via api__<Api>`. An actor who performs the BUC or a step
  is drawn performing the use case, with `%% derived ... via buc__<Buc>`.
- `--buc` keeps the use cases the BUC contains, directly or through a step.

## Business flow (`flow`)

- `flowchart TD`; each flow is `subgraph flow__<id>` holding its steps.
- Between steps: `-->|precedes|`, `-->|branches|`, `-.->|excepts|`, `-->|repeats|`. An
  unlabelled `-.->` (`covers`) runs from a step to the use cases, APIs, events, and timers
  it covers.
- A step one actor performs (`performs(Actor, Step)`) sits in `lane__<Flow>__<Actor>`. A
  step several actors perform has an unlabelled `-.->` from each. Without
  `performs(Actor, Step)` there are no lanes.
- A BUC without a flow gives `%% kinds: (none)`.

## Screen transitions (`screen`)

- `screen__A -->|<use case label>| screen__B` is `navigates(A, B).via(UseCase)`; match the
  use case by the `%% via screen__A -> screen__B usecase__<id>` line, not the label.
  `-->|navigates|` has no `.via`.
- `screen__A -.->|業務上の順番| screen__B` with a `%% derived` line is no transition: two
  consecutive steps in one actor's lane display A, then B, and no `navigates` joins them.
  Treat it as a candidate `navigates`.
- A screen with no edge is `lint` `screen-no-transition`.
- `--buc` keeps the BUC's screens and flows; a `navigates` to another BUC's screen shows
  only without `--buc`.

## Event chains (`--event`)

<!-- derived-from ../../../docs/cli-reference.md#diagram -->

`--event <EventId>` draws the causal chain that starts at the event, in every kind. Repeat it
for several events. The diagram draws the union of their chains.

- The chain starts at the use cases that raise the event. It follows each event's
  `triggers`, including every use case of a triggered BUC, then the events those use cases
  raise, and so on until nothing new is reached.
- A BUC that only contains a reached use case is drawn for context. Its other use cases
  stay out.
- `sequence` numbers the use cases that raise the selected events first, then each wave of
  triggered use cases, sorted by id within a wave.
- `er` and `information` draw the entities the chain touches, without following `relate` to
  other entities. `state` draws each state model a use case in the chain moves, whole.
- `event` also draws a derived trigger edge from an event to each use case of a BUC it
  triggers, with a `%% derived` line that names the BUC.
- The header reads `scope=event:<id>[,<id>]`.

`--event` is one scope. `diagram` refuses it together with `--buc`, `--usecase`,
`--entity`, `--actor`, or `--all`, and refuses an unknown event id.

`codegen --format json --event <EventId>` slices the use case contracts by the same chain
(`../../rdra-ish-implement/references/contracts.md#the-json-contract`).

For CRUD coverage use `rdra-ish csv src/ --kind matrix`, not a diagram.
