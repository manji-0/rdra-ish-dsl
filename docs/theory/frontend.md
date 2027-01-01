# The front end: from the parsed files to the semantic model

<!-- derived-from ../language-reference.md -->
<!-- derived-from ./claims.md#f-the-front-end -->

This document describes main at `fe4f154c`.

This document states what the front end guarantees, for rows F1 to F6 of the
[claims inventory](./claims.md#f-the-front-end). The front end is what runs between the parser
([syntax.md](./syntax.md)) and the builder: the resolver, which loads the files and their
imports (`core-root/resolver.rs`, `core-root/project.rs::load_project`), and
`analysis/mod.rs::build_model`, which turns the items into the `SemanticModel`. Every engine reads
that model, and so does the semantic reference (claim I1 names the parser and `build_model` as
what the two share). A fault here that drops, merges or misreads a declaration moves every engine
and the reference alike, and no comparison between them shows it.

Code is cited as `file.rs::symbol`, relative to `crates/rdra-ish-core/src/` unless the path starts
with `core-root/` (the same crate, for symmetry with syntax.md), `cli/` (`crates/rdra-ish-cli/`)
or `lsp/` (`crates/rdra-ish-lsp/`), or is a path from the repository's root (`proofs/`,
`scripts/`, `samples/`).

## What the order of the items decides

The language reference says a file holds, in any order, declarations, entity bodies, predicate
calls and rules. Two things do follow the order of the statements:

- a split use case runs its groups in `invokes` order (language-reference.md, "Transactions");
- the `<n>` of a rule's name (`Forbidden_<E>_<n>`, `Inv_<E>_<n>`, ...) counts the rules of its
  kind, of every entity, in statement order (`lifecycle/build/preds/entity_rules.rs::push_invariant`;
  the language reference gives only the name pattern).

So F1 moves the declarations among the statements and keeps the statements in their order. Moving
a statement can rename a rule or reorder a use case's groups, which is a different model.

## Claims F1 to F6

### F1: the built system does not depend on layout or spelling

**Claim.** For an error-free model, each of these builds the same system, up to the renaming:
formatting the source (`format_source`); moving its declarations anywhere among its statements;
spreading its items over several files in the same order; renaming every declared name `N` to
`QxN`, and every name that starts with `n_` for a declared `N` (the key column `<parent>_id` a
relate derives from its parent's name, and a column so named) to start with `qxn_`. "The same
system" is compared by names alone: the variables and their domains, the actions, the rules, the
initial states, the reachable states, the labelled edges, and what a full run reports (violated
rules and deadlocks).

**Argument.** The front end resolves each name by lookup, not by position: declarations are
registered before any statement reads them (variations first, since column types name them), and
the statements are read in their order whatever the declarations around them. A name is a key; a
renaming that renames every occurrence, and every name derived from it, maps each lookup to the
renamed one.

**Evidence.** D: `lifecycle/tests/frontend.rs::layout_and_names_do_not_change_the_built_system_shard_0`
to `_shard_5`, the models in shards by path, build every corpus case and formal-verification
sample that builds without an error at two rows per entity and `Int 0..3`, has no clock, and
has at most 600 states (`MOST_STATES`), and each of its five layouts (the four of this claim
and F6's), explore each system naively,
and compare them by names. `::layout_and_names_do_not_change_the_built_system_on_the_whole_corpus`
(main only) asserts that more than 80 models are compared. A fault planted by hand, which clears
the unique sets of the first declared entity, is caught as a difference between the layouts. F3's
probes are what hold the `UnknownColumn` of a key set over a column that does not exist
([below](#three-readings-the-tests-hold)): the renamed layout renames a key column with its
parent, so its key sets name columns that exist.

### F2: the front end and the build return on every input

**Claim.** `build_model` returns without panicking on every AST `parse` returns, the best-effort
AST of an input with errors included, and `TransitionSystem::build` returns on every model
without an error.

**Argument.** The language server builds the model of every keystroke's best-effort AST, so a
panic there loses that analysis (`lsp/src/catch_panic.rs` keeps the server up). No proof is offered; the test below is the evidence.

**Evidence.** U: `lifecycle/tests/frontend.rs::the_model_and_the_build_return_on_truncated_and_mutated_samples_shard_0`
to `_shard_5`, the files in shards by path, run both on a prefix and a mutation of every sample and corpus file under 20 KB, each call under
a 20-second watchdog.

### F3: no reference is ignored without a word

**Claim.** In an error-free model, replacing any occurrence of a declared name or column outside
its own declaration by a name nothing declares makes `build_model` report an error or a warning.

**Argument.** Every reference the front end reads goes through a lookup that reports a miss. `.global()` on a rule or a property reads no argument and refuses any (`GlobalRequiresNoArguments`), and so do `.lemma()` on a rule (`LemmaRequiresNoArguments`), `.apart()` on a write (`ApartRequiresNoArguments`), `.many()` on a use case's `creates` (`ManyRequiresNoArguments`) and `.optional()` on a `relate` (`OptionalRequiresNoArguments`), which the analysis reads for their presence alone (`analysis/predicate_process/mod.rs::presence_arguments`), so no name there goes unread (`analysis/integration_tests/constraint.rs::global_with_an_argument_is_an_error`, `::lemma_with_an_argument_is_an_error`, `::apart_with_an_argument_is_an_error`, `::many_with_an_argument_or_on_another_write_is_an_error`, `::optional_with_an_argument_is_an_error`). `.each(...)` on a use case's `updates` takes one entity and is given once; any other use of it is `EachInvalid` (`analysis/predicate_process/mod.rs::process_each`, `analysis/integration_tests/constraint.rs::each_takes_one_entity_on_a_use_cases_update`). The other arguments read as names are refused unless each is one: a `relate`'s `.role(...)`, `.on_delete(...)` and `.on_update(...)` take exactly one name and its `.key(...)` and `.references(...)` one or more, any other argument list being `RelateOptionArguments` (`analysis/fk.rs::relation_options`), and a `.role(...)` that picks a key takes names alone (`RoleArguments`, `analysis/constraint/mod.rs::role_arguments`); the names are then looked up as roles, actions or columns. An argument where a condition goes, among a rule's conditions, in `.when(...)`, `.then(...)`, a quantifier or `.assert(...)`, that is none of the forms the slot reads (a comparison; a condition's name in a rule's `.when(...)`; a leading column and value in a one-entity invariant's `.when(...)` or `.then(...)`; a mark in a `.lemma()` rule, each resolved by a lookup that reports a miss) is `TypeMismatch` (`analysis_diag.rs::push_not_a_condition`), and so is an expression in `belongs(..).by(...)`, so no name there is left out (`analysis/integration_tests/arguments.rs::a_relate_option_with_an_argument_it_does_not_read_is_an_error`, `::a_role_that_picks_a_key_takes_names_only`, `::a_name_where_a_condition_goes_is_an_error`, `::belongs_by_takes_media_and_strings_only`). The
claim is what the test probes; the argument is a reading of the lookups it exercises.

**Evidence.** U: `lifecycle/tests/frontend.rs::an_unknown_name_in_place_of_any_reference_is_reported_shard_0`
to `_shard_11`, the models in shards by path, probe every corpus case and formal-verification
sample, one probe per name and the kinds of the tokens around it.
`::an_unknown_name_in_place_of_any_reference_is_reported_on_the_whole_corpus` (main only)
asserts more than 1,000 probes.

### F4: a column a rule reads has a variable

**Claim.** Every column a rule, a condition or a property of a built system reads has a variable
in the system, or the build reports why not (`DerivedColumnRead` for an arithmetic `@derived`
column it cannot work out, or another error of the build, such as `DomainTooLarge`, whose column has no variable on
purpose). In a build that reports no error, a read with no variable is a fault of the builder:
the build stops as a tool error, and a debug or `shadow` build panics with `shadow:`.

**Argument.** Which columns get a variable is decided before the predicates are built
(`lifecycle/build/naming.rs`, the reading of D2), and an atom reads a column through
`lifecycle/build/preds/atoms.rs::read_slot` (the reads by other paths are under
[Threats to validity](#threats-to-validity)), which records a read that finds no variable
for `lifecycle/build/mod.rs::unread_columns`, which stops the build on the first one when the
build has no error diagnostic. `lifecycle/build/mod.rs::Builder::finish` decides that before
`select` applies a scope, so an error that `--entity` defers, such as a `DomainTooLarge` of an
entity outside the scope, still counts.

**Evidence.** R: every build. U: `lifecycle/tests/frontend.rs::a_property_comparing_two_int_columns_reads_both`,
a property that compares two Int columns of which nothing else reads one as a number;
`cli/tests/check_cli.rs::an_entity_scope_defers_a_domain_too_large_column_a_rule_reads`, where
`--entity A` defers the `DomainTooLarge` of a column of `B` a rule reads, and `check` and
`verify` report the error instead of stopping as a tool error.

### F5: `@per` builds the system of its explicit expansion

**Claim.** An error-free model with `entity X @per(P)` builds the system of the model that
spells out its expansion ([semantics.md, "Entities per parent"](./semantics.md#per)): the
`none "Not issued"` value in front of `status`'s values with `@default(none)` (or, when `X` declares no `status`, `status: Enum(none "Not issued", issued "Issued") @default(none)`), and `relate(X, P, 1:1)` after the
declaration. In every reachable state of it each parent slot `p` has exactly one present
`X` row that names it, the row of slot `p`.

**Argument.** `analysis/per.rs::expand` rewrites the items before anything reads them, so every
later stage, the builder, the exports and the reference among them, reads the explicit model.
The second sentence, for each parent slot below `X`'s slot count, is a theorem of the deep
embedding over that model's shape:
`Deep.per_one_child` (`proofs/lean/RdraIsh/Deep/Per.lean`), from `Deep.per_init` (D4 starts the
rows present under their own parent slot) and `Deep.per_frame` (no step creates, deletes, moves
or relinks one, which the errors of `analysis/per.rs::check` rule out, and an update keeps a
row's existence and owners, D8). Those are all the parent slots by the build, not by the
theorem: `X` has as many slots as `P`, since another count is the build error
`IdentityStartSlots` ([semantics.md, "Entities per parent"](./semantics.md#per)).

**Evidence.** M: the Lean theorems, checked by `scripts/check-lean-proofs.sh`. D:
`lifecycle/tests/reference/per.rs::per_builds_the_system_of_its_explicit_encoding_on_random_models`
(main only) writes 400 random `@per` models (`lifecycle/tests/reference/gen.rs::per_pair`: a parent always updated, and at
random created and deleted, `B @per(A)`, at times a nested or a sibling `@per`, with and without a declared
`status`) and their expansion by hand, and compares the built systems (`lifecycle/ts_dump.rs::TransitionSystem::ts_dump`);
`lifecycle/tests/reference/per.rs::microblog_oidc_with_per_builds_the_system_of_its_explicit_form` compares
`samples/microblog-oidc`, whose tokens are `@per(Grant)`, with its explicit form
(`lifecycle/tests/microblog_protocol_explicit.rdra`) at the bounds of `check` and `verify`;
and `lifecycle/tests/reference/per.rs::the_builder_agrees_with_the_reference_on_random_per_models` holds the builder to the
reference interpreter on 200 of them, which checks on its own reading that each `@per` entity
starts as the claim says (`semref/interp.rs::per_start`), and refuses, failing the sweep, one
that does not. An `N:1` planted by hand in place of `1:1` fails the first two and the third. U:
the tests of `analysis/integration_tests/per.rs` hold, against hand-written expectations, the
errors of `analysis/per.rs::check` (a create or delete of the `@per` entity, a row moved to
another parent, the same move implied by a `transitions`, `sets`, `chooses` or an invoked API;
`check` rejects a `drives`, and a link on another key, the same way, which no test writes) and the expansion's `none` value and `1:1` key:
`analysis/integration_tests/per.rs::a_per_entity_is_neither_created_nor_deleted`,
`::a_per_row_is_never_moved_to_another_parent`, `::a_per_row_is_never_moved_by_an_implied_update`
and `::per_adds_none_to_the_declared_status_and_a_one_to_one_key`.

### F6: a bare name resolves by the kind of its slot

**Claim.** A bare name that declarations of several kinds share resolves to the one whose kind
the slot it is written in takes ([language-reference.md, "Kind-qualified
references"](../language-reference.md#kind-qualified-references)), and is an ambiguity error
only where the slot takes more than one of them. An error-free model therefore builds the same
system when an actor takes an entity's name.

**Argument.** `analysis/arg_resolve.rs::resolve_arg` takes the kinds of its slot (the predicate
signature, or what a chain method reads) and, for a bare name, looks it up as `kind::Name` for
each kind the slot takes; one answer is the node, several an ambiguity, none the reading
without a slot kind. No predicate slot takes both an actor and an entity, and actors are no
variable, action or rule of the system. The analysis records each resolution by file and span
(`model/mod.rs::SemanticModel::resolved_refs`), which the language server reads.

**Evidence.** D: F1's test has the layout "actors named as entities" (`lifecycle/tests/frontend.rs::clashing`),
which renames each actor declared once to the name of an entity declared once and declares an
actor for each entity left, and builds the same system on every compared model; with the
slot rule removed by hand, every one of them fails. `lifecycle/tests/reference/per.rs::microblog_oidc_builds_the_same_system_with_its_entity_named_as_its_actor`
names `samples/microblog-oidc`'s `MemberAccount` `Member` beside its actor `Member` and
compares the systems. U: the language server's tests
(`lsp/src/refs.rs::an_actor_and_an_entity_of_one_name_are_told_apart`) tell the two
apart in references and go to definition. No Lean proof: name resolution is not part of the
deep embedding, whose models name entities by index.

## Three readings the tests hold

- **A key set over a column that does not exist is an error.** A composite `@pk(..)`,
  `@unique(..)` or `@index(..)` that names no column of its entity is `UnknownColumn`
  (`analysis/fk.rs::check_key_column_sets`). The builder leaves out a set whose columns it
  does not hold (`lifecycle/build/preds/entity_rules.rs::unique_columns`), and renaming a parent renames
  its key column `<parent>_id`, so without the error a `@unique(room_id, slot)` loses its rule
  without a word. Held by F3's probes (a `@unique` column replaced by an unknown name).
- **A property that compares two Int columns with `==` or `!=` reads both as numbers.**
  `lifecycle/build/naming.rs` counts a property's `a == b` between columns as a rule's (`typed`), so an
  Int column that nothing else reads as a number has a variable. Read with no variable,
  `always(Item.qty != lim)` would be refused as `UnsupportedComparison`, as a comparison of a
  column with no variable is (Threats to validity, F4). The semantic reference has the
  same reading written again (`semref/interp.rs::numbers`), so its probe of every build cannot
  show a fault here; that error and
  `lifecycle/tests/frontend.rs::a_property_comparing_two_int_columns_reads_both` do.
- **A bare right-hand name of a property that is no column is an error.**
  `always(Item.qty != limm)` is `UnknownColumn` (`analysis/property.rs::lower_atom`). Held by
  F3's probes.

## Threats to validity

- **The models.** F1 and F3 run on the corpus and the formal-verification samples, which are
  single files; the import scopes of a multi-file project (`import_scope.rs`) are exercised by
  their own tests, not by these.
- **F1's bounds.** Systems past 600 states at two rows per entity are skipped, as are models
  with a clock, and two layouts that differ only past the bound are not told apart.
- **F3's probes.** One probe per name and context: a reference whose resolution depends on more
  than the tokens next to it can be missed. A name in the second argument of a
  `refines(..).maps(low, high)` is not probed: it names the refined model, which the front end
  does not read and `rdra-ish refines` resolves (`RefinesUnknownName`). A name replaced by one nothing declares is the only
  mutation; a name replaced by another declared name (a wrong reference that resolves) is not
  probed. A probe replaces a name the corpus or a sample writes, so an argument in a form no
  model writes (a second argument to a `relate` option, a name after a rule's conditions) is
  not probed: that the analysis reads or refuses it rests on the tests of
  `analysis/integration_tests/arguments.rs` and on a reading of the chain readers.
- **F5's errors.** `analysis/per.rs::check` rejects a write of `X` in a use case that
  creates a parent `Q` of `X`: an `updates(N, X)` beside a `creates(N, Q)` of the same node `N`
  (the use case or one API), and an update that `transitions`, `sets`, `chooses`, a `drives`
  effect, a link or an invoked API's `updates` implies, in the step that creates `Q` or an
  earlier one (`PerEntityMoved`). A create in a step before the one that writes the row is
  accepted: the build compares the row's owner with the created parent there and binds none
  (`lifecycle/build/links.rs::owner_bindings`). That these errors cover every step that would
  move a row is read from `owner_bindings` and held by
  `analysis/integration_tests/per.rs::a_per_row_is_never_moved_by_an_implied_update`, not
  proved: the premise of `Deep.per_frame` (no step moves a row) rests on them. The Lean model
  has no link writes, while `check` rejects a `links`, `relinks` or `unlinks` of `X`
  outright only on the `@per` key (on another key only in the step that creates a parent of `X`
  or an earlier one, as `PerEntityMoved`); that such a write on another key leaves the `@per` key's owner alone is read from
  `lifecycle/build/links.rs::Builder::link_effects`.
- **F4.** It holds for the reads that go through `lifecycle/build/preds/atoms.rs::read_slot`; a read of a variable by another
  path is not covered. A temporal property that compares a column with no variable, or two
  columns not both Int-typed nor of one domain, is the error `UnsupportedComparison`, as a
  rule's comparison is
  (`cli/tests/check_cli.rs::a_property_comparing_a_column_with_no_var_reports_unsupported_comparison`).
  An `unchanged` of a String or Int-like column with no variable, `.when` or not, reads no
  variable for it and holds, since no step writes the column, except where a `drives`
  comparison reads the column, where it is `UnsupportedComparison`
  (`cli/tests/check_cli.rs::unchanged_of_a_column_with_no_var_holds`); the semantic reference
  reads these properties the same way
  (`lifecycle/tests/reference/deep.rs::a_property_on_a_column_with_no_variable_reads_alike_on_both_sides`).
  A column a `relate(..).key(..)` adopts is read through the relate's owner: a comparison with
  `null` or `present` reads whether the owner links it, a comparison with a value is
  `UnsupportedComparison` (`lifecycle/tests/owners.rs::a_rule_reads_an_optional_key_through_its_owner`,
  `::a_key_compared_with_a_value_is_unsupported`), and `unchanged` of it reads the owner
  (`cli/tests/check_cli.rs::unchanged_of_a_key_column_reads_its_owner`). A property that reads
  a column of a published entity is `UnsupportedComparison`, as
  [semantics.md, D2](./semantics.md#d2) states
  (`cli/tests/check_cli.rs::a_property_reading_a_published_column_reports_unsupported_comparison`).
