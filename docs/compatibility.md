# Compatibility

This page states what rdra-ish keeps stable across releases. rdra-ish follows semantic
versioning: a change that breaks a covered item needs a major release, a minor release adds
to the covered surface and fixes bugs, and a patch release fixes bugs only. The `### Breaking`
section of the [changelog](../CHANGELOG.md) records each break with its rewrite.

The page covers releases. Between two releases, `main` may change a default, an output line
or a verdict, and the `Unreleased` section of the changelog lists each such change. This
page describes `main`, so it changes in the same change as the behavior it describes.

## What a major release protects

### The language

<!-- constrained-by ./language-reference.md -->
- **Syntax.** A model that loads keeps loading. A form is removed only in a major
  release, after the [deprecation period](#deprecation).
- **Meaning.** For a given model, `check` and `verify` report the same verdict within the
  same bounds: the same exit status and the same set of error names. The bounds are the
  values the [`bounds:` line](#bounds) prints. A check that ends `not decided` has no
  verdict yet: a minor release may decide it, as `ok` or as a counterexample. A run under
  `--deny-undecided` already exits 1 on it.
- **Diagnostic names.** The names in `error[<Name>]`, `warning[<Name>]`, and
  `info[<Name>]` (see [Diagnostics](./state-derivation.md#diagnostics)) and the lint rule
  ids (such as `api-contract-missing`) keep their meaning. A finding keeps its severity
  when that severity decides the exit status: turning a warning into an error, or adding
  a lint error, is a breaking change. A new warning or info finding is not.
- **`// expect` headers.** The header grammar in
  [Sample expectations](./formal-verification.md#sample-expectations) and the names it
  matches are stable, so a sample's expectation keeps holding. A `verify` line reads `ok` or
  `fail <Names>`; `tlc=` is allowed only on a line whose flags hold `--with-tlc`.

### The command line

<!-- constrained-by ./cli-reference.md -->
- **Subcommands and flags.** Each subcommand and flag in the
  [CLI reference](./cli-reference.md) keeps its name, its meaning, and the values it takes,
  such as each `--kind` and `--format`. Of `codegen`, only `--lang` and `-o` are
  covered, as [The TypeScript types of `codegen`](#the-typescript-types-of-codegen) and
  [The Rust and Go types of `codegen`](#the-rust-and-go-types-of-codegen) state.
  `export --kind typescript-states` and `states --format typescript` are removed: each is a
  usage error that names `codegen <INPUTS> --lang ts -o <FILE>.ts`. `verify`'s
  `--tlc-jobs` and `--tlc-workers` are covered, and so are `RDRA_TLC_JOBS` and
  `RDRA_TLC_WORKERS`, which stand in for them: each sets how the TLC runs are scheduled
  and changes no verdict.
- **The default of `verify`.** `verify` decides every check with its native checker and
  starts no JVM. `--with-tlc` runs TLC beside it and fails the run when the two decide a
  check differently. `--backend` is removed: `--backend tlc` is a usage error that names
  `--with-tlc`.
- **Exit status.** `0` is a clean run. `1` is a run that found errors, failed to load a
  model, or could not run a tool it needs (such as `verify --with-tlc` without `tlc`). `2`
  is a usage error: an unknown subcommand or flag, or a `--format` the kind does not take.
  `101` is a tool bug: the run panicked. stderr then holds a `tool error:` line that says
  so, whose wording may change between releases; only the exit code is kept.
  `141` is a run whose reader closed the output early, as `head` does.
- **Machine-readable output.** The `--format json` keys of `lint`, `next`, `list`, and
  `states`, and the `--format csv` columns of `lint`, `list`, `states`, and `csv`, as the
  CLI reference and [Output formats](./state-derivation.md#output-formats) document them. A
  release may add a key or append a column. It does not rename, remove, or reorder one. In
  `next`, a stage's `slug` is its stable id. Its `stage` value (`"2"`, `"7A"`) is a
  display label that a change to the stage order renumbers.
- **The `bounds:`, `result:`, and `tlc_result:` lines.** Their form stays parseable as the
  CLI reference shows it. Every `verify` run that reaches its checks prints `result:` with
  `ok`, `not decided`, `counterexample`, or `tool_error`: the verdict of the whole run.
  `ok` means exit 0 with nothing undecided, so a script that reads only this line never
  misses a failure; `counterexample` means a check or a state-model error of the entity
  cones failed the run; `not decided` means nothing failed but a cap, the budget,
  `--deny-unproved`, or a `.lemma()` neither the proof nor a cone decided left something
  open (exit 0, or 1 under `--deny-undecided`); `tool_error` means a tool bug or a failed
  TLC run. `tlc_result:` has the form `ok|counterexample|tool_error`, gives TLC's verdict,
  and prints only under `--with-tlc`.

### The Mermaid diagrams

<!-- constrained-by ./cli-reference.md#encoding-contract -->
A diagram is written so that a program can read every fact back from the text. That
encoding is covered, as [Encoding contract](./cli-reference.md#encoding-contract) states
it and `crates/rdra-ish-cli/tests/diagram_contract.rs` checks it on every sample:

- The `%%` header lines: `%% rdra-ish diagram=<kind> scope=<scope> model=<path>`,
  `%% layers:`, `%% kinds:`, and `%% omitted:`.
- Node ids `<kind>__<Id>`, the same id in every kind, and `variation__<Variation>__<value>`
  for a variation's value.
- `:::<kind>` on each node, one `classDef <kind>` per kind, and the Mermaid shape of each
  kind.
- The edge-label rule: an edge has no label exactly when the kinds of its ends imply one
  relation.
- The `%%` comment lines in the body, such as `%% desc` and `%% derived`.

The order of nodes and messages is covered where the encoding contract states one, as for
the robustness and sequence kinds. The layout a renderer draws, any order the contract does
not state, and the colors in a `classDef` are not covered.

### The TypeScript types of `codegen`

<!-- constrained-by ./cli-reference.md#codegen -->
<!-- constrained-by ./design/algebraic-codegen.md#generated-code-style -->
`codegen` is experimental except for the types it prints. For TypeScript the contract covers
`rdra-ish codegen <INPUTS...> --lang ts [-o <FILE>]` on a model that `check` passes.
For such a model, the command writes one TypeScript module to stdout, or to `<FILE>`
with `-o`, and exits 0, unless the model hits a `NameCollision` (see the list of what is
not covered below). The module declares the types and the companion objects below with
these names and shapes. `crates/rdra-ish-cli/tests/codegen_contract.rs` pins them for a
model that uses every column type, every naming rule, and every rule form below.

The types take the shapes of
[Generated code style](./design/algebraic-codegen.md#generated-code-style). Every type is a `type` alias, and every object type is `Readonly<{ ... }>`. A companion
object has the name of its type and is declared `as const`; a member that is a function is
written as a property (`parse: (value: unknown) => ...`).

A type name is a model id in PascalCase. `_`, `-`, and spaces split the id into words. The
first letter of each word becomes upper case, and the other letters stay as written. A
name that does not start with an ASCII capital letter gets the prefix `V`. When two values
of one tag column give the same name, the first value keeps it. The later values get the
suffix `2`, `3`, and so on.

- **Results and errors.** `Result<T, E>` is
  `Readonly<{ ok: true; value: T }> | Readonly<{ ok: false; error: E }>`, with the companion
  `Result.ok(value)` and `Result.err(error)`. `InvalidValue` is
  `Readonly<{ kind: "InvalidValue"; type: string; reason: string }>`, and `InvalidRow` is
  `Readonly<{ kind: "InvalidRow"; entity: string; column: string | null; reason: string }>`.
  The text of `type` and `reason` is not covered.
- **Scalars.** `Money`, `Decimal`, `Date`, and `DateTime`, each declared as
  `string & { readonly __brand: "<Name>" }`. Each has a companion with
  `is: (value: unknown) => value is <Name>` and
  `parse: (value: unknown) => Result<<Name>, InvalidValue>`, the only way to make one
  without a type assertion. `Money` and `Decimal` take decimal text
  (`-?[0-9]+(\.[0-9]+)?`), `Date` takes `YYYY-MM-DD`, and `DateTime` takes an ISO 8601 date
  and time with a `Z` or an offset. The day is one of the calendar, the year is not 0000, the
  time is below 24:00 and the offset below 16:00, as PostgreSQL takes them, and the
  time in UTC is in the years 1 to 9999. The companions of `Money`, `Decimal` and `DateTime` also have
  `compare: (a, b) => number`, the order by value.
- **Id types.** `<Entity>Id` for each entity with a one-column primary key of a type other
  than `Enum` or a variation. It is the key column's type from the table under
  **Properties**, with `& { readonly __brand: "<Entity>Id" }`. For example, an `Int` key gives
  `number & { readonly __brand: "OrderId" }`. It has the companion of a scalar: `is` and
  `parse`, which takes a safe integer for an `Int` key and any string for a `String` key.
  An entity whose primary key has two or more columns gets a `Readonly` object of them in key
  order, each with its type from the same table. Its name is `<Entity>Id`, or `<Entity>Key`
  when the model gives another type that name. Its companion has `key: (id) => string`, one
  text per id. An entity whose key holds its state column has no id type.
- **Value sets.** `<Variation>` for each variation, and `<Entity><Column>` for each inline
  `Enum` column of an entity. Each is a union of string literals, one for each value as it
  is written in the model. Its companion has `values`, every value in model order (a
  `readonly` tuple), and `parse: (value: unknown) => Result<<Name>, InvalidValue>`.
- **State types.** An entity whose tag column is an inline `Enum` with at least one value
  is a state type. The tag column is chosen from the columns that `transitions` names:
  `status`, else a column whose name ends in `_status`, else the first such column by name.
  `<Entity>Kind` is the union of one string literal per value of the tag column: the
  value's type name (`"Pending"`). When a value set already has that name, it is
  `<Entity>StateKind`. Each value `v` gets a type `<Entity><V>`, including a value that no
  use case reaches, with the property `kind: "<V>"`, one property for each column of the
  entity other than the tag, and the seal `[$sealed]: true`, whose key the module does not
  export: only `fromRow` and the transition functions make a state. A column named `kind` is the property `kind_` there.
  `<Entity>` is the union of these types. Its companion has
  `fromRow: (row: <Entity>Row) => Result<<Entity>, InvalidRow>`, which fails on a row whose
  column holds a value its state rules out, and `toRow: (state: <Entity>) => <Entity>Row`,
  which cannot fail. An entity whose `Enum` only `sets` writes, with no `transitions`, is not
  a state type.
- **Row types.** `<Entity>Row` for each state type: a type with one property for each
  column of the entity, each under its column name. The tag column takes its value set,
  and no column is narrowed. `parse<Entity>Row(value: unknown): Result<<Entity>Row,
  InvalidRow>` reads one from outside (a store, the wire): each column through the parser
  of its type, so a scalar of another shape, a value outside a value set, or a number that
  is not an integer gives `InvalidRow` naming the column.
- **Marked columns.** A column marked `@personal` or `@secret` is `Sensitive<T>` in a state
  type, where `T` is its type below, and `Sensitive<T> | null` when it is nullable there. In
  the row type it is `T`. `Sensitive<T>` has `expose(): T`, and `Sensitive.of(value)` makes one;
  its text and its JSON hold no part of the value. A model with a mark declares `Sensitive`, so
  a model type of that name fails with a `NameCollision`. Adding or removing a mark changes the
  type of the column, as any change of the model does.
- **Properties.** The name of a property is the column name, except `kind_` above. The
  property type follows the column type:

  | Column | TypeScript |
  |---|---|
  | `Int` | `number` |
  | `String` | `string` |
  | `Bool` | `boolean` |
  | `Money`, `Decimal`, `Date`, `DateTime` | the scalar of the same name |
  | a variation | its value set |
  | an inline `Enum` | `<Entity><Column>` |
  | the entity's one-column primary key | `<Entity>Id` |
  | a key column to a parent's one-column primary key | the parent's `<Parent>Id` |
  | a column of a key to a parent's primary key over several columns | the type of the parent's column |

- **Nullability.** A `@null` column is `T | null`. In a state type, a rule of the entity
  narrows the column for each state that the rule names. The column is then `T` where the
  rule makes it present, and `null` where the rule makes it null. Here `x` is a `@null`
  column other than the tag, `v` is a value of the tag column, and only these rules narrow:
  - `required(E, .., x == present, ..)` makes `x` present in every state, and
    `x == null` makes it null in every state. Each such conjunct narrows, whatever the
    other conjuncts are.
  - `forbidden(E, tag == v, x == present)` makes `x` null in `v`, and `x == null` makes
    `x` present in `v`. The tag atoms may be several `tag == v` and `tag in (..)` atoms,
    which name the states they all allow, or none, which names every state. Besides them,
    the rule holds exactly one atom, on `x`.
  - `invariant(E).when(tag == v).then(.., x == present, ..)` makes `x` present in `v`,
    and `x == null` makes `x` null. The `when` holds at least one tag atom of the forms
    above and no other atom. Each such conjunct of the `then` narrows, whatever the other
    conjuncts are.

  A `forbidden` or `invariant` with a `.when(Cond)` guard narrows nothing, and neither
  does a rule on a derived column. When two rules narrow one column in opposite ways in one
  state, the column stays `T | null` in that state. A minor release does not add a rule
  form that narrows, because that would change the type of a column in a model that the
  contract already covers.

The contract does not cover the following:

- the comments and doc comments;
- the order of declarations and properties;
- the bodies of the companions' functions and of `parse<Entity>Row`, beyond what is said
  above, and the private declarations (whose names start with `$`);
- the header and its obligation and candidate lists;
- `assertNever`;
- the transition functions, results, events, run marks, rule checks, `NotEnabled`,
  `NotFound`, `Rejected`, `InvalidArgument`, `StoreFailed`, `<UseCase>Error`,
  `ExpectedSource`, and dispatchers;
- the types of entities that are not state types, and of DTOs, and their parsers;
- which models fail with a `NameCollision`: the experimental declarations share the
  namespace, so a new one can collide with a model's name. A model type named `Result`,
  `assertNever` or `Symbol` (which the seal calls) fails with one, and a model name that
  takes a derived name (`parse<Row>`) pushes that name to a trailing `_`;
- the contracts (`<UseCase>UseCase`), the conformance port and harness, and the probe and
  `tsconfig.rdra.json` that `codegen --code` writes;
- the output of `--no-seal`;
- the output of `--allow-failing`.

### The Rust and Go types of `codegen`

<!-- constrained-by ./cli-reference.md#codegen -->
<!-- constrained-by ./design/algebraic-codegen.md#generated-code-style -->
Since v6.0.0 the contract covers the same types in Rust and Go: `rdra-ish codegen <INPUTS...>
--lang rust` or `--lang go`, with or without `-o <FILE>`, on a model that `check` passes. The
output is one Rust module or one Go file. The rules above hold for which entities get which
types, for type names, for the type a key column takes, and for which columns a rule narrows
in a state. `codegen_contract.rs` pins the declarations of both languages for the same model.

| Part | Rust | Go |
|---|---|---|
| Scalars | `Money` with `FromStr`, `TryFrom<String>`, `Display` and `as_str` | `type Money string` with `ParseMoney` and `Valid`; `Money`, `Decimal` and `DateTime` also have `Compare` |
| `Int`, `String`, `Bool` | `i64`, `String`, `bool` | `int64`, `string`, `bool` |
| `@null` | `Option<T>` | `*T` |
| Ids | `OrderId` with `From<i64>` or `From<String>`, `FromStr`, `Display` and `get` | `type OrderId int64` or `string`, with `ParseOrderId` |
| Ids over several columns | a struct with one `pub` field per column | a comparable struct with one field per column |
| Value sets | an enum with `ALL`, `as_str`, `FromStr` and `Display` | a string type, `<Set><Value>` constants, `<Set>Values`, `Valid` and `Parse<Set>` |
| A state | a struct with private fields and one method per column | an interface with one method per column |
| A state type | `enum Order` with a case per state, `kind`, `From` of each state, and one method per column that every state has with one type | `interface Order` with `Kind`, `RuleViolations` and one method per column that every state has with one type, `OrderVisitor` and `MatchOrder` |
| The kind | `enum OrderKind` | a string type with constants |
| Rows | `OrderRow`, `Order::from_row`, `into_row`, and the `TryFrom` and `From` they stand for | `OrderRow` with `json` tags, `OrderFromRow`, `OrderToRow` |
| Refusals | `InvalidValue`, `InvalidRow` | `*InvalidValue`, `*InvalidRow` |
| A marked column of a state | `Sensitive<T>` with `new`, `expose` and `into_exposed` | `Sensitive[T]` with `SensitiveOf` and `Expose` |

- In Rust a column that is a keyword is a raw identifier (`r#type`), or takes a trailing `_`
  where Rust allows none (`self_`). In Go a column is a field or a method in PascalCase. A
  column named `kind` is `kind_` or `Kind_` in a state.
- In Rust each covered type implements `Debug`, `Clone`, `PartialEq` and `Eq`; a scalar, an id
  and a value set implement `Hash` too. `Money`, `Decimal` and `DateTime` compare and hash by
  value ([Comparing amounts and times](./codegen.md#comparing-amounts-and-times)); v6.0.0
  compared their text. A row with a marked column implements `Debug` instead of
  deriving it, without the values. A later minor may derive more.
- A state in Rust or Go is made only by a row's conversion or a transition function: its
  fields, and the Go methods that close an interface, are not part of the contract. A Go
  interface of a state may gain a method in a minor release, since no code outside the package
  can implement it.
- The text of an error is not covered.

What the contract leaves out of the TypeScript output it leaves out of these too: the
functions, results, errors of a use case, events, dispatchers, contracts, harness and commit
part, the records of entities that are not state types, and the header. The output of
`--package`, and of `serde`, `async` and the other keys of `[code.rust]` and `[code.go]`, is
not covered.

### The TLA+ export

<!-- constrained-by ./formal-verification.md#mapping -->
These names in `export --kind tla` and `verify` output are stable, so a script or a `.cfg`
written by hand can name them:

- Invariants: `Forbidden_<E>_<n>`, `Inv_<E>_<n>`, `Required_<E>_<n>`, `Exclusive_<E>_<n>`,
  `MultiForbidden_<E>_<n>`, `MultiInv_<E>_<n>`, `Quantifier_<E>_<n>`, `Check_<E>_<column>_<n>`,
  `Unique_<Child>_<role>`, `Unique_<Entity>_<columns>`,
  `Unique_<Entity>_<columns>_where_<columns>`, `MinCard_<Child>_<role>`,
  `MaxCard_<Child>_<role>`, `DanglingKey_<Child>_<role>`, `EventOverflow_<E>_<Ev>_<UC>` (a
  [counted trigger](./state-derivation.md#counted-triggers)), and `TypeOK`.
- Properties: `AfterAssert_<UC>_<n>`, each temporal property under its declared name, and
  `Fair_<P>`. A `precedes` property adds the variable `<P>_seen` and the operator
  `<P>_latch` in a module whose `.cfg` checks it.
- Variables and constants: `<E>_exists`, `<E>_<col>`, `<Child>_owner_<Parent>`, `now`,
  `InstanceCount`, and `IntRange`. `<E>_vars` is the tuple of an entity's variables, for an
  entity with two or more; it is claimed last, so a column `vars` keeps `<E>_vars`.
- State-model specs of `export`: the modules `StateModel_<E>` with their cfgs
  `StateModel_<E>.cfg` and `StateModel_<E>_witnesses.cfg`, and their invariants
  `Deadlock_<E>_<col>_<s>` and `Witness_<E>_<col>_<s>`, which have the names of the
  findings `check` prints.

`<n>` is the rule's index among the model's rules of that kind, in load order, so it moves
when the model adds a rule of the same kind before it, on any entity. That is a change to
the model, not to the tool.

A name that another name already took gets the first free `_<k>` suffix, `k` from 2, that
no other item of the module is named. The suffix appears only on a collision, so a model
with no collision keeps every name above:

- A rule name yields to a temporal property's id and an earlier rule's name, in `check` and
  in the module alike. Ids may hold `_`, so `Cart.Line_qty` and `Cart_Line.qty` both give
  `Check_Cart_Line_qty_0`; the second check is `Check_Cart_Line_qty_0_2`.
- In the module, the properties, the rules, and `Fair_<P>` come first, in that order. A
  variable, an `<E>_Ids` set, or an action spelled like one of them yields: a property
  `Job_status` beside the column `Job.status` keeps its name, and the variable is
  `Job_status_2`. A use case's id does not move a rule's or a property's name.
- Among the rest, an `<E>_Ids` set comes before a variable, a variable before a later
  variable, a variable before an action, and an action before a `<P>_seen` or `<P>_latch`.
  A column `run_Go` beside the run mark of a split use case `Go` gives `Job_run_Go` and
  `Job_run_Go_2`.
- The `Rep_<var>` and `Succ_<action>` tables of a reduced cone, and its `S_class`, yield to
  every other name but a state-model spec's `Deadlock_` and `Witness_` invariants, which
  yield to every other name.
- The files `export` writes yield in this order: the whole-model module keeps the name `-o`
  gives it, then each `StateModel_<E>` and its `StateModel_<E>_witnesses` cfg, compared
  ignoring case.
- The files `verify` writes yield in this order: the whole-model module keeps the name `-o`
  gives it, then each check's `Cone_<name>`, then the `_Full` and `_WF` modules, the
  whole-model run `<whole>_<P>`, and the rerun cfg `<module>_rest<n>.cfg`. File names are
  compared ignoring case, as macOS and Windows compare them, so properties `Ready` and
  `ready` write `Cone_Ready.tla` and `Cone_ready_2.tla`.

The module layout is not covered: the operator bodies, the order of definitions, the
cone files `verify` writes, and how the use cases split into actions may change in a
minor release.

## What is not covered

- **The Rust crates' API.** `rdra-ish-core`, `rdra-ish-syntax`, `rdra-ish-emit`,
  `rdra-ish-lsp`, and `rdra-ish-cli` are internal. Their public items may change in a minor
  release. Depend on the CLI and its output, not on the crates.
- **Generated sample documents and their generators.** `design-doc.md` and `prd.md` in the
  samples, `scripts/gen-clinic-ops-docs.py`, and the other scripts under `scripts/`.
- **The agent skills' file layout.** The files under `skills/` and their names.
- **Message wording.** The text of a human-readable message may change. Its diagnostic
  name may not.
- **Which counterexample prints.** `verify` prints the native checker's counterexample: the
  shortest trace or lasso explicit BFS finds, or, for a cone the symbolic engine decides, a
  valid trace it finds on its set, which may be longer. It may differ from the one TLC picks,
  and from one release to the next.
- **Performance and state counts.** Run time, memory, and the number of states a run
  explores or prints.
- **The `tlc:` lines of `verify --with-tlc`.** Their form, and the cost a cone, property, or
  whole-model run ends with (wall time, `-Xmx`, workers), may change in any release. Read
  TLC's verdict from `tlc_result:`.
- **`RDRA_TLC_HEAP=states`.** Experimental: how it sizes a TLC run's heap from the states
  BFS counted may change or go away in any release.
- **Diagram layout.** Where a renderer places the nodes, as above.
- **`refines`, `overlays` and `rdra-ish refines`.** Experimental (#683): the blocks' form,
  `.retries`, the command's flags and output, and which constructs it maps may change in any
  release.
- **The rest of `codegen`, and `check --code`.** All of `codegen` except
  its types in [TypeScript](#the-typescript-types-of-codegen) and in
  [Rust and Go](#the-rust-and-go-types-of-codegen) is experimental: its other flags, the parts
  of the output that those sections exclude, and `--format json`. So are `check --code`, the `[code]` tables of `rdra.toml`, and the
  `Code*` findings. Any of them may change or be removed in any release.
- **The proof of `verify` and `.lemma()`.** `verify` runs the proof unless `--no-prove`;
  `--no-prove`, `--prove`, `--deny-unproved` and `--z3` keep their meaning. What the proof
  prints is experimental: the `proved:` / `unproved:` / `lemma:` lines, which rules prove,
  and the clause the `OK:` line gains may change in any release. So is the
  `.lemma()` marker: `check` checks a lemma like any rule, but `verify` runs no cone of its
  own for one. A lemma no cone holds and the proof leaves unproved is `not decided`, but one
  a cone holds and that only fails at two instances can pass `verify`. Do not mark a rule the
  model must keep as a lemma. With z3 found, the proof also bears on the verdict:
  it decides a cone neither engine can finish (`decided by proof`), and an unproved rule's
  escalation can fail the run with a counterexample at more instances than the `bounds:`
  line prints. `--no-prove` gives the verdict of the printed bounds alone.
- **The `certify:` line of `verify --certify`.** Its form, and the size up to which a system
  is compared, may change in any release. A difference stays a `tool_error`.
- **`verify --plan`.** Experimental: the flag, the JSON it writes, and which launches it
  lists may change or go away in any release.
- **`verify --havoc-split`.** Experimental: the flag, which cones it splits, and what
  `RDRA_ISH_HAVOC_STATS` prints may change or go away in any release.

## Bounds

<!-- constrained-by ./formal-verification.md#approximations-and-limitations -->
Every result holds within the bounds its `bounds:` line prints: the instances per entity,
the Int range, and the state cap (none unless `--max-states` gives one).
A release may change a default bound or cap. That is not a breaking
change, and the changelog records it. A result that changes for a model within the same
printed bounds is a breaking change, unless it fixes a bug that the changelog names.

To keep a result reproducible across releases, pass the bounds a command takes as flags
instead of relying on the defaults: `--instance-count`, `--int-range-max`,
`--max-patterns`, and `--max-states` for `check`, `states`, and `verify`. The default of
`--max-patterns` follows `--instance-count` in `states`; it cuts the list of rows `states` prints
and changes no finding, and `check` and `verify`, which list none, accept it and read nothing of it. `--max-states` has no default. The [Bounds](./state-derivation.md#bounds) table lists each
command's defaults. The [work budget](./cli-reference.md#work-budget) (`--work`) can leave a cone
undecided as `--max-states` does. The [memory limit](./cli-reference.md#memory-limit)
(`--memory`, none by default) changes no result: a run that passes it ends with an error. How
much memory a run takes may change in any release.
[Known verification gaps](./formal-verification.md#known-verification-gaps) lists what the
bounds leave unchecked.

## Deprecation

A form that a later major release removes goes through these steps:

1. A minor release deprecates it. The form still loads and means what it meant. Each use
   prints a warning that names the rewrite.
2. The form stays deprecated for at least one minor release.
3. `fmt --write`, or a migration script under `scripts/` when `fmt` cannot express the
   rewrite, turns each use into the new form.
4. A major release removes it. A removed form fails to load with a message that names its
   rewrite.
