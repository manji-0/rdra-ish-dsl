use thiserror::Error;

#[derive(Debug, Error)]
pub enum RdraError {
    #[error("api '{api}' reuses route {method} {path} already used by api '{other}'\n  hint: give each API a unique method+path pair")]
    DuplicateApiRoute {
        api: String,
        other: String,
        method: String,
        path: String,
    },

    #[error("unknown import '{name}' from module '{module}'\n  hint: check the name is declared in that module")]
    UnknownImportName { name: String, module: String },

    #[error("unknown module '{module}'\n  hint: declare `module {module}` in an included .rdra file, or fix the import path{similar}")]
    UnknownImportModule { module: String, similar: String },

    #[error("duplicate module '{module}'\n  hint: each module path must be declared in exactly one file")]
    DuplicateModule { module: String },

    #[error("undefined symbol: {id}{}", import.as_ref().map_or(String::new(), |module| format!("\n  hint: {id} is defined in module {module}, which this file does not import; add `import {module}`")))]
    UndefinedSymbol {
        id: String,
        /// A loaded module that declares `id` and the file does not import, on the first
        /// such error of the file.
        import: Option<String>,
    },

    #[error("ambiguous reference: '{id}' matches multiple declarations ({kinds})\n  hint: if kinds differ, qualify with `kind::{id}`; if the same kind appears in multiple modules, use `import M as a` then `a.{id}`")]
    AmbiguousReference { id: String, kinds: String },

    #[error("duplicate import alias '{alias}'\n  hint: each `import … as alias` name must be unique in the file; rename one alias")]
    DuplicateAlias { alias: String },

    #[error("type mismatch in predicate '{pred}': argument '{id}' has kind {actual}, expected {expected}\n  hint: {hint}", hint = type_mismatch_hint(pred, id, actual))]
    TypeMismatch {
        pred: String,
        id: String,
        actual: String,
        expected: String,
    },

    #[error("duplicate definition: '{id}' is already defined with the same kind\n  hint: each element id must be unique per kind across all imported files")]
    DuplicateDefinition { id: String },

    #[error("requirement metadata is only valid on requirement '{id}' declarations\n  hint: move priority/source/stakeholder/owner/acceptance/status/risk/rationale clauses to a `requirement` declaration")]
    RequirementMetadataOnNonRequirement { id: String },

    #[error("ADR metadata is only valid on adr '{id}' declarations\n  hint: move adr_status/context/decision/consequence/accepted/rejected/reason clauses to an `adr` declaration")]
    AdrMetadataOnNonAdr { id: String },

    #[error("api metadata is only valid on api '{id}' declarations\n  hint: move method/path/idempotency/mode/auth clauses to an `api` declaration")]
    ApiMetadataOnNonApi { id: String },

    #[error("non-functional metadata is only valid on nfr or constraint '{id}' declarations\n  hint: move metric/target/window/slo/availability/resilience/audit/logging/retention/privacy clauses to an `nfr` or `constraint` declaration")]
    NfrMetadataOnInvalidKind { id: String },

    #[error("field metadata is only valid on field '{id}' declarations\n  hint: move access/required/source/input/derived clauses to a `field` declaration")]
    FieldMetadataOnNonField { id: String },

    #[error("usecase metadata is only valid on usecase '{id}' declarations\n  hint: move precondition/postcondition/guard/alternative/error clauses to a `usecase` declaration")]
    UseCaseMetadataOnNonUseCase { id: String },

    #[error("N:M relation between '{from}' and '{to}' requires .via(Junction)\n  hint: declare a junction entity and attach it, e.g.:\n    entity {from}{to} \"..\" {{ id: Int @pk }}\n    relate({from}, {to}, N:M).via({from}{to})\n  equivalently:\n    relate({from}{to}, {from}, N:1)\n    relate({from}{to}, {to}, N:1)")]
    NMRelation { from: String, to: String },

    #[error(".via(...) is only valid on relate(..., N:M)\n  hint: use `relate(A, B, N:M).via(Junction)` or drop `.via` for 1:1 / 1:N / N:1")]
    ViaOnlyForNM,

    #[error(".via(...) must name a single entity junction\n  hint: write `relate(A, B, N:M).via(JunctionEntity)`")]
    ViaRequiresEntity,

    #[error("navigates(...).via(...) must name one use case, once\n  hint: write `navigates(FromScreen, ToScreen).via(UseCase)` with the use case whose operation moves the user")]
    NavigatesViaRequiresUseCase,

    #[error(".via(...) junction '{via}' must be distinct from relate endpoints '{from}' and '{to}'\n  hint: declare a separate junction entity, e.g. `entity {from}{to} \"..\" {{ id: Int @pk }}` then `.via({from}{to})`")]
    ViaMustBeDistinct {
        from: String,
        to: String,
        via: String,
    },

    #[error("self N:M relate('{entity}', '{entity}', N:M) is not supported\n  hint: use an explicit junction entity that is not '{entity}'")]
    SelfNMRelation { entity: String },

    #[error("junction '{junction}' is used as .via for multiple N:M pairs ({pairs})\n  hint: give each N:M relation its own junction entity so composite unique and FK meaning stay unambiguous")]
    SharedJunctionVia { junction: String, pairs: String },

    #[error("FK conflict: entity '{entity}' already has a column '{col}' that conflicts with auto-generated FK\n  hint: name the key with `.role(...)` so it generates other columns, or adopt the column with `.key({col})`")]
    FkConflict { entity: String, col: String },

    #[error("entity '{child}' has two relate keys with role '{role}'\n  hint: add `.role(...)` to one of them so each key gets its own columns and owner")]
    DuplicateRelateRole { child: String, role: String },

    #[error("{statement} cannot tell which key joins {pair}: roles {roles}\n  hint: name one with `{statement}.role({first})`")]
    AmbiguousOwnerLink {
        /// The statement that joins them, such as `.along(...)`.
        statement: String,
        /// `'A' and 'B'`.
        pair: String,
        roles: String,
        first: String,
    },

    #[error(".role({role}) names no key {on}\n  hint: use the role of such a key, or the parent id of one without `.role(...)`: {roles}")]
    UnknownOwnerRole {
        role: String,
        /// Where the key would be, such as `on .along(A, B)`.
        on: String,
        roles: String,
    },

    #[error(".{method}(...) on relate(..., N:M) has no key to shape: an N:M holds no key of its own\n  hint: write the junction's two keys as `relate(Junction, A, N:1).{method}(...)` and `relate(Junction, B, N:1)` instead of `.via(Junction)`")]
    KeyOptionOnManyToMany { method: String },

    #[error(".role(...) picks the key of the .along(...), .has(...) or .none(...) before it, and this constraint has none before it\n  hint: put `.role(...)` after `.along(A, B)`, `.has(...)` or `.none(...)`, or drop it")]
    RoleWithoutJoin,

    #[error(".role({role}) on {pred}(...) names no row it writes\n  hint: add `updates({usecase}, {entity}).role({role})`, which writes the row that the key of this role names, or drop `.role(...)` to write the use case's own row")]
    RoleNotUpdated {
        pred: String,
        usecase: String,
        entity: String,
        role: String,
    },

    #[error("`.role(...)` on updates(...) {detail}\n  hint: `updates(UseCase, Entity).role(role)` writes the row that a key of another row the use case writes names")]
    UpdatesRoleInvalid { detail: String },

    #[error("{pred}(...) names no condition, so it states no rule\n  hint: add the condition it forbids or requires, such as `{pred}(Entity, column == value)`")]
    RuleWithoutCondition { pred: String },

    #[error("exclusive(...) names {got} condition(s) and needs two or more: it says at most one of them holds\n  hint: list the conditions that must not hold together, `exclusive(Entity, a == x, b == y)`")]
    ExclusiveNeedsTwo { got: usize },

    #[error("invariant(...) states no rule: it has no `.then(...)`, `.has(...)` or `.none(...)`\n  hint: add `.then(column == value)` for what must hold, or `.none(Related.column == value)` / `.has(...)` for what the related rows must not or must match")]
    InvariantWithoutConsequence,

    #[error("invariant(...).then(...) has no `.when(...)` to say which rows it holds on\n  hint: add `.when(column == value)`; for a rule on every row write `required(Entity, column == value)`")]
    InvariantWithoutWhen,

    #[error("`{mark}` reads a run or raised mark, which only a `.lemma()` rule's conditions, `.when(...)` and `.then(...)` may read\n  hint: add `.lemma()` to a `forbidden` or `invariant` that states a fact for `verify --prove`, or compare the row's columns instead")]
    MarkOutsideLemma { mark: String },

    #[error("`{mark}` names step {step}; a run is past step 1 or later\n  hint: write `in_run(UseCase, k)` with k from 1 to the use case's steps minus one, or `in_run(UseCase)` for any step")]
    MarkStepOutOfRange { mark: String, step: String },

    #[error(".{method}(...) names no condition on a related entity\n  hint: write `.{method}(Related.column == value)`")]
    QuantifierWithoutCondition { method: String },

    #[error("`{call}(..)`: {reason}")]
    TallyMisfit {
        /// `sum` or `count`.
        call: String,
        reason: String,
    },

    #[error(".{method}(...) needs a count first, a whole number from 1 to 255{}\n  hint: write `.{method}(3, Related.column == value)`", found.as_ref().map_or(String::new(), |f| format!(", not `{f}`")))]
    QuantifierCountInvalid {
        method: String,
        /// The first argument as written, when there is one.
        found: Option<String>,
    },

    #[error(".{written}(...) is {meaning}\n  hint: {fix}")]
    QuantifierCountSpelling {
        /// `at_least(1`, as written up to the count.
        written: String,
        meaning: String,
        fix: String,
    },

    #[error(".along({path}) does not run from {ends}, which `.{method}(...)` counts, each entity once\n  hint: write `.along({fix})`, the key path from the anchor to the counted entity, or drop `.along(...)` to count the rows one key joins to the anchor")]
    QuantifierAlongShape {
        method: String,
        /// `Anchor to Related`.
        ends: String,
        /// The path as written.
        path: String,
        /// The shortest key path from the anchor to the counted entity, or, without one, the
        /// anchor, the other path entities in order, and the counted entity.
        fix: String,
    },

    /// A `.has`, `.none` or counting `invariant` compares a column of an entity it binds no
    /// row of.
    #[error("`{call}` compares {other}, and there it reads {reads} only\n  hint: {fix}")]
    QuantifierConditionScope {
        /// `.when(...)`, `.none(...)` or the like, or `sum(..)`.
        call: String,
        other: String,
        reads: String,
        fix: String,
    },

    #[error("after({usecase}) asserts nothing\n  hint: add `.assert(Entity.column == value)` for what holds after '{usecase}' runs")]
    AfterWithoutAssert { usecase: String },

    #[error(".label(...) on {pred}(...) takes one quoted string\n  hint: write `.label(\"the rule in plain words\")`")]
    RuleLabelArg { pred: String },

    #[error(".label(...) is written twice on one {pred}(...)\n  hint: keep one `.label(\"...\")`; it names the rule")]
    DuplicateRuleLabel { pred: String },

    #[error("entity '{entity}' is declared @per({parent}): {reason}\n  hint: {hint}")]
    PerStatusColumn {
        entity: String,
        parent: String,
        reason: String,
        hint: String,
    },

    #[error("entity '{entity}' is declared @per of itself\n  hint: name another entity, whose rows each have one '{entity}' row")]
    PerOfItself { entity: String },

    #[error(
        "the @per declarations form a cycle: {entities}
  hint: a @per chain must end at an entity that is no @per of another"
    )]
    PerCycle { entities: String },

    #[error("relate({child}, {parent}, ..) repeats the key `@per({other})` on entity '{entity}' implies\n  hint: remove the relate; `@per` joins each '{entity}' row 1:1 to its '{other}' row")]
    PerRelateRepeated {
        entity: String,
        other: String,
        child: String,
        parent: String,
    },

    #[error("{verb}({writer}, {entity}): entity '{entity}' is declared @per({parent}), so its rows exist from the start, one per '{parent}' row\n  hint: a @per row is neither created nor deleted; it starts at `status == none`, which `transitions({writer}, {entity}.status, none -> ...)` leaves")]
    PerEntityWritten {
        verb: String,
        writer: String,
        entity: String,
        parent: String,
    },

    #[error("{writer} updates '{entity}' beside a create of its parent '{created}', which moves the @per row of '{entity}' to the created '{created}' row\n  hint: a @per row stays with its parent; write the two in separate use cases")]
    PerEntityMoved {
        writer: String,
        entity: String,
        created: String,
    },

    #[error("missing @pk: entity '{entity}' used as FK target has no @pk column\n  hint: add `id: Int @pk` (or another @pk column) to entity '{entity}'")]
    MissingPk { entity: String },

    #[error(".key(...) on relate({child}, {parent}, ..) names {got} column(s) but '{parent}' has a {want}-column key\n  hint: list one '{child}' column per '{parent}' key column, in key order")]
    KeyArity {
        child: String,
        parent: String,
        got: usize,
        want: usize,
    },

    #[error(".key(...) names '{column}', which entity '{child}' does not declare\n  hint: declare the column on '{child}', or drop `.key(...)` to generate it")]
    KeyColumnUndefined { child: String, column: String },

    #[error(".key(...) column '{child}.{column}' is {got} but the parent key column '{parent_column}' is {want}\n  hint: give '{column}' the type {want}")]
    KeyTypeMismatch {
        child: String,
        column: String,
        got: String,
        parent_column: String,
        want: String,
    },

    #[error(".key(...) column '{child}.{column}' already holds another relate's key\n  hint: give each relate its own key columns")]
    KeyColumnShared { child: String, column: String },

    #[error("cardinality range '{range}' is out of range: the low end is 0 or 1, the high end 1 or *\n  hint: write `0..*`, `1..*`, `0..1` or `1..1`")]
    MinCardOutOfRange { range: String },

    #[error("'{card}' puts a range on the parent side: a range counts the children per parent\n  hint: write that side as `1`, and add `.optional()` when a child may have no parent")]
    MinCardOnParentSide { card: String },

    #[error("'{card}' puts a range on an N:M, which holds no key of its own\n  hint: give the junction's keys the range, `relate(Junction, A, 1..*:1)`, instead of `.via(Junction)`")]
    MinCardOnManyToMany { card: String },

    #[error("unknown referential action '{got}' in .{method}(...)\n  hint: use one of cascade, restrict, set_null, set_default, no_action")]
    UnknownRefAction { method: String, got: String },

    #[error("IO error reading '{path}': {msg}")]
    IoError { path: String, msg: String },

    #[error("syntax error in '{path}': {msg}")]
    SyntaxError { path: String, msg: String },

    #[error("deprecated syntax in '{path}': {msg}")]
    DeprecatedSyntax { path: String, msg: String },

    #[error("circular import detected among files: {}; `import {closing}` in {closing_file} closes the cycle\n  hint: move what the files share into a module that imports none of them, or drop that import", files.join(", "))]
    CircularImport {
        files: Vec<String>,
        /// The module path of the import that closes the cycle.
        closing: String,
        /// The file that holds that import.
        closing_file: String,
    },

    #[error("usecase '{usecase}' writes '{entity}' in its own transaction, transaction {step} of {usecase} ({step} of {count})\n  hint: it has no FK link to the use case's FK-grouped writes; if it must be atomic with them, model the operation through an API boundary")]
    SeparateTxInferred {
        usecase: String,
        entity: String,
        /// The transaction's step number, as `<UC>_<step>` in `check` and `verify`.
        step: usize,
        /// The use case's steps: its transactions that write an entity that is not published.
        count: usize,
    },

    #[error("unknown column: entity '{entity}' has no column '{col}'\n  hint: check the column name in the entity definition{}", generated_key_hint(.col))]
    UnknownColumn { entity: String, col: String },

    #[error("`@check` on '{entity}.{column}' is arithmetic, not a condition\n  hint: write a comparison such as `@check({column} >= 0)`; put arithmetic in `@derived`")]
    ArithNotInCheck { entity: String, column: String },

    #[error("arithmetic in `@derived` of '{entity}.{column}' reads '{operand}', which is {operand_type}\n  hint: `+ - *` take Int, Money or Decimal columns and integers")]
    ArithTypeMismatch {
        entity: String,
        column: String,
        operand: String,
        operand_type: String,
    },

    #[error("`@derived` of '{entity}.{column}' cannot derive the date: {reason}\n  hint: write a date column of the entity and a length of time: `delivered_at + days(30)`, `starts_at - hours(4)`")]
    DerivedDateUnsupported {
        entity: String,
        column: String,
        reason: String,
    },

    #[error("`@derived` of '{entity}.{column}' is {kind}, which cannot derive a {col_type} column\n  hint: a condition derives a Bool column; arithmetic derives an Int, Money or Decimal column, and a date with a length of time (`delivered_at + days(30)`) a Date or DateTime column")]
    DerivedTypeMismatch {
        entity: String,
        column: String,
        kind: String,
        col_type: String,
    },

    #[error("derived column '{entity}.{column}' carries `{annotation}`\n  hint: a derived column follows from its expression; drop `{annotation}`, or put it on a column the expression reads")]
    DerivedColumnAnnotation {
        entity: String,
        column: String,
        annotation: String,
    },

    #[error("derived columns of '{entity}' read each other in a cycle: {cycle}\n  hint: a derived column follows from its expression; derive one column of the cycle from stored columns")]
    DerivedColumnCycle { entity: String, cycle: String },

    #[error("`@derived` of '{entity}.{column}' reads {size} comparisons once the derived columns it reads are substituted, over the limit of {limit}\n  hint: derive the column from stored columns, or from fewer derived columns")]
    DerivedChainTooLarge {
        entity: String,
        column: String,
        size: u64,
        limit: u64,
    },

    #[error("use case '{usecase}' writes derived column '{entity}.{column}'\n  hint: a derived column follows from its expression; write the columns it reads instead")]
    DerivedColumnWritten {
        entity: String,
        column: String,
        usecase: String,
    },

    #[error("invalid enum value: column '{col}' has no variant '{value}'\n  hint: declared variants are: {allowed}")]
    InvalidEnumVariant {
        col: String,
        value: String,
        allowed: String,
    },

    #[error("'{dto}.{field}' already maps to a column\n  hint: a DTO field carries one column; delete the second `maps_field`")]
    DuplicateFieldMapping { dto: String, field: String },

    #[error("InvalidPathMapping: '{api}.{param}' maps to no column: {reason}\n  hint: write `maps_field(Api.param, Entity.column)` once for a `{{param}}` in the path of the `api`")]
    InvalidPathMapping {
        api: String,
        param: String,
        reason: String,
    },

    #[error("CountedTriggerInvalid: {detail}\n  hint: write `triggers(Event, UseCase).counted(k)` with a whole number k from 1 to {max}")]
    CountedTriggerInvalid { detail: String, max: u8 },

    #[error("{detail}\n  hint: write `reads(Source, Entity).by(column, ...).order(column.desc, ...).page(cursor | offset)`, or end it with `.count()` / `.sum(column)`")]
    InvalidQueryShape { detail: String },

    #[error("{detail}\n  hint: write `index(Entity, column, column.desc, ...).where(...)` or `unique(Entity, column, ...).where(...)`")]
    InvalidIndex { detail: String },

    #[error("{detail}\n  hint: write `no_overlap(Entity, start, end).by(column, ...).where(...)` over two number or date columns")]
    InvalidNoOverlap { detail: String },

    #[error("`.references({columns})` names columns of '{parent}' that are neither its primary key nor one of its unique sets\n  hint: mark them `@unique` (or `@unique(a, b)`) on '{parent}', or drop `.references` to refer to its primary key")]
    ReferencesNotUnique { parent: String, columns: String },

    #[error("entity '{entity}': `rows {written}` is not a row count\n  hint: write a whole number, such as `rows 1000000` or `rows \"1e6\"`")]
    InvalidRowEstimate { entity: String, written: String },

    #[error(
        "column '{col}' of '{entity}': `{written}` is not a type this column takes\n  hint: {hint}"
    )]
    InvalidTypeArgs {
        entity: String,
        col: String,
        written: String,
        hint: String,
    },

    #[error("column '{col}' of '{entity}': `{written}` {reason}")]
    InvalidColumnCondition {
        entity: String,
        col: String,
        written: String,
        reason: String,
    },

    #[error("column '{col}' of '{entity}': the default `{value}` breaks the column's own condition, {condition}")]
    DefaultOutsideCondition {
        entity: String,
        col: String,
        value: String,
        condition: String,
    },

    #[error("ValueOutsideRange: {usecase} sets {column} to {value}, outside its `{range}`")]
    ValueOutsideRange {
        usecase: String,
        column: String,
        value: i64,
        range: String,
    },

    #[error("CopyOutsideCondition: {usecase} sets {target} to the value of {copied}, and no value meets both conditions")]
    CopyOutsideCondition {
        usecase: String,
        /// The column with its conditions, `B.v (String(3..9))`, as `copied` is.
        target: String,
        copied: String,
    },

    #[error("column '{col}' of '{entity}': `{written}` {reason}")]
    InvalidColumnFunction {
        entity: String,
        col: String,
        written: String,
        reason: String,
    },

    #[error("a brace `{{A, B}}` in `.along(...)` is for a `holds` body; `{pred}` takes a path with no brace\n  hint: write one `{pred}` per branch, each with `.along(..)` to its entity")]
    AlongBranchOutsideHolds { pred: String },

    #[error(".along({path}) has no entity before its brace to join the branches from\n  hint: name the entity the braced ones are joined to first, as in `.along(Parent, {{A, B}})`")]
    AlongBranchWithoutStem { path: String },

    #[error(".along({path}) names {entity} twice; a guard reads one row of each entity, so a second branch to it joins the same row\n  hint: drop the repeated branch, or name the sibling entity meant")]
    AlongBranchRepeated { path: String, entity: String },

    #[error("`.{method}(...)` counts {entity}, which is on a branching `.along(...)` path\n  hint: count it along a path with no brace, in a condition of its own")]
    AlongBranchCounted { method: String, entity: String },

    #[error("`{pred}` has both `.global()` and `.along(...)`\n  hint: `.along(...)` limits the rule to related rows and `.global()` says it is meant for every combination; keep one")]
    GlobalWithAlong { pred: String },

    #[error("`.global()` on `{pred}` takes no arguments\n  hint: write `.global()`; it says the rule is meant for every combination of rows, and nothing reads an argument to it")]
    GlobalRequiresNoArguments { pred: String },

    #[error("`.lemma()` on `{pred}` takes no arguments\n  hint: write `.lemma()`; it marks the rule as a fact for the proof, and nothing reads an argument to it")]
    LemmaRequiresNoArguments { pred: String },

    #[error("`.apart()` on `{pred}` takes no arguments\n  hint: write `.apart()`; it says the written row need not be joined to the other rows of the use case, and nothing reads an argument to it")]
    ApartRequiresNoArguments { pred: String },

    #[error("`.many()` on `creates` takes no arguments\n  hint: write `.many()`; it says one call creates one row of the entity or more, and nothing reads an argument to it")]
    ManyRequiresNoArguments,

    #[error("`.each(...)` on `updates` is not valid: {detail}\n  hint: write `updates(CancelOrder, OrderLine).each(Order)`; the call then changes every order line of its order that the lines of the use case apply to")]
    EachInvalid { detail: String },

    #[error("`.optional()` on `relate` takes no arguments\n  hint: write `.optional()`; it makes the key nullable, and nothing reads an argument to it")]
    OptionalRequiresNoArguments,

    #[error(
        "`.{method}(...)` on `relate` takes {}\n  hint: {}",
        relate_option_takes(method),
        relate_option_hint(method)
    )]
    RelateOptionArguments { method: String },

    #[error("`.role(...)` on `{pred}` takes the names of keys\n  hint: write `.role(ship_to)`: a key's role, or its parent id when it has none; an expression, a dotted name or an empty `.role()` names no key")]
    RoleArguments { pred: String },

    #[error("`.{method}(...)`: {reason}\n  hint: write {}", peer_hint(method))]
    SameColumns { method: String, reason: String },

    #[error("`@end` on column '{col}' of '{entity}': only an `Enum` or variation column has states to end at\n  hint: delete `@end`, or type the column as `Enum(...)`")]
    EndOnNonEnumColumn { entity: String, col: String },

    #[error("column '{owner}.{column}' carries both `@personal` and `@secret`\n  hint: keep one: `@personal` for data about a person, `@secret` for a credential")]
    SensitivityConflict { owner: String, column: String },

    #[error("`{annotation}` on column '{entity}.{column}', which is {role}\n  hint: a key's value spreads to the rows, ids and messages that name the row; key the entity by a value of its own, and mark a separate column")]
    SensitiveKeyColumn {
        entity: String,
        column: String,
        annotation: String,
        role: String,
    },

    #[error("`{annotation}` on column '{entity}.{column}', which `transitions` moves\n  hint: a state is named in diagrams, findings and generated types, so it cannot be hidden; drop `{annotation}`")]
    SensitiveStateColumn {
        entity: String,
        column: String,
        annotation: String,
    },

    #[error("SensitiveValueUnmarked: '{reader}' takes the value of '{source_column}', which is `{annotation}`, and has no mark\n  hint: add `{annotation}` to '{reader}'")]
    SensitiveValueUnmarked {
        source_column: String,
        annotation: String,
        reader: String,
    },

    #[error("DtoConditionWider: `{own}` on '{field}' takes values that '{column}' does not: the readers hold the field to `{inherited}` as well\n  hint: narrow it, or remove it to leave the condition to the column")]
    DtoConditionWider {
        field: String,
        own: String,
        column: String,
        inherited: String,
    },

    #[error("DtoConditionUnmeetable: no value of '{field}' meets both its `{own}` and the `{inherited}` of '{column}', which it maps to\n  hint: let the two overlap")]
    DtoConditionUnmeetable {
        field: String,
        own: String,
        column: String,
        inherited: String,
    },

    #[error("DtoConditionNotInherited: the readers do not hold '{field}' to the `{condition}` of '{column}': the two have different types\n  hint: give the field the type of the column, or a condition of its own")]
    DtoConditionNotInherited {
        field: String,
        column: String,
        condition: String,
    },

    #[error("DtoCheckNotRead: no generated reader checks `@check({check})` on '{field}': {why}\n  hint: check it in the use case the API invokes")]
    DtoCheckNotRead {
        field: String,
        check: String,
        why: String,
    },

    #[error("`@end({value})` on column '{col}' of '{entity}': '{value}' is not one of its values\n  hint: declared values are: {allowed}")]
    UnknownEndValue {
        entity: String,
        col: String,
        value: String,
        allowed: String,
    },

    #[error("InvalidDtoList: '{field}' cannot hold that list: {reason}\n  hint: a list field of a `dto` is `lines: List(OrderLineRequest, 1..50)`, where OrderLineRequest is another `dto`")]
    InvalidDtoList { field: String, reason: String },

    #[error("column '{col}' of '{entity}' is typed by '{name}', which names no variation\n  hint: declare `variation {name} \"Label\" {{ value ... }}` and import it, or use an inline `Enum(...)`")]
    UnknownColumnType {
        entity: String,
        col: String,
        name: String,
    },

    #[error("invalid variation value: '{value}' is not a value of variation '{variation}'\n  hint: declared values are: {allowed}")]
    InvalidVariationValue {
        variation: String,
        value: String,
        allowed: String,
    },

    #[error("condition '{condition}' declares both `combines` and `holds`\n  hint: with a `holds` body the variation and state-model links are derived from the columns it names; delete the `combines` lines, or delete `holds` and keep `combines` for traceability only")]
    ConditionCombinesWithBody { condition: String },

    #[error("condition '{condition}' already has a `holds` body\n  hint: list every comparison in one `holds(...)`; the comparisons are an implicit conjunction")]
    ConditionSecondBody { condition: String },

    #[error("`combines` links condition '{condition}' to '{entity}.{col}', which is not a lifecycle column\n  hint: a state model is a column named by `transitions`; to link a variation write `combines({condition}, SomeVariation)` instead")]
    ConditionCombinesAttribute {
        condition: String,
        entity: String,
        col: String,
    },

    #[error("`combines` target '{target}' names both variation '{variation}' and a column of entity '{entity}'\n  hint: write `variation::{variation}` to mean the variation, or rename the variation or the column")]
    AmbiguousCombinesTarget {
        target: String,
        variation: String,
        entity: String,
    },

    #[error("transitions second argument must be `Entity.column`, got '{got}'\n  hint: write `transitions(CapturePayment, Order.status, pending -> paid)`")]
    InvalidTransitionsColumnRef { got: String },

    #[error("refines takes the path of the model this one refines, as a string, got '{got}'\n  hint: write `refines(\"../order\")`, a `.rdra` file or a directory relative to this file")]
    RefinesPath { got: String },

    #[error("a model refines at most one other model, and this one already has a `refines(...)`\n  hint: merge the blocks into one")]
    RefinesTwice,

    #[error("{detail}\n  hint: write `.maps(LowEntity, HighEntity)`, `.maps(LowEntity.column, HighEntity.column)`, `.maps(LowUseCase, HighUseCase)`, `.stutter(LowUseCase, ...)`, or `.variant(LowEntity.column == value, ...)`")]
    RefinesMapForm { detail: String },

    #[error("'{name}' is mapped twice in `refines(...)`\n  hint: each entity, column and use case of this model is mapped at most once")]
    RefinesMappedTwice { name: String },

    #[error("{detail}\n  hint: write `overlays(\"app.rdra\").implements(Publish).by(SendPublish, HandlePublish).commit(HandlePublish)`: `.by(...)` lists every step that implements the upper use case and `.commit(...)` names the one of them that commits it")]
    OverlayForm { detail: String },

    #[error("the upper model `{path}` of this overlay cannot be read: {detail}\n  hint: `overlays(...)` takes a `.rdra` file or a directory, relative to the file that holds the block")]
    OverlayUpper { path: String, detail: String },

    #[error("`.implements({name})` names no use case of the upper model `{upper}`\n  hint: an overlay implements a use case the upper model declares")]
    OverlayUnknownUpper { name: String, upper: String },

    #[error("`{name}` is a use case of the upper model, so it cannot be a step of `.implements({upper})`\n  hint: a step is a use case this overlay declares; the upper model's use cases are inherited as they are")]
    OverlayStep { name: String, upper: String },

    #[error("`{name}` is hidden in this overlay: `.implements({name})` replaces it with `{commit}`\n  hint: name `{commit}` instead; the upper model's use case is not part of the elaborated model")]
    OverlayHidden { name: String, commit: String },

    #[error("this overlay declares column `{column}` of `{entity}` again, and the upper model already has it\n  hint: an entity with the name of an upper entity adds columns to it; write only the new ones")]
    OverlayRedeclared { entity: String, column: String },

    #[error("`entity {entity}` of this overlay extends the entity of the upper model, and carries {clauses}, which an extension drops\n  hint: an entity with the name of an upper entity adds columns to it and nothing else; its description, table and other clauses are the upper model's")]
    OverlayExtension { entity: String, clauses: String },

    #[error("`{usecase}` writes {what}, which the upper model declares\n  hint: an overlay writes only the columns and entities it adds (a `transitions`, `sets`, `creates` or `deletes` of the upper model's state is the upper model's own); `updates` and `reads` of an upper entity are allowed")]
    OverlayEffect { usecase: String, what: String },

    #[error("{detail}\n  hint: this is outside the first milestone of overlays (docs/design/layered-lifecycles.md)")]
    OverlayUnsupported { detail: String },

    #[error("{detail}\n  hint: `.retries(n)` bounds the requests of an `.implements(U)`: a step of it other than the commit creates the request, an entity the overlay adds with a mandatory N:1 key to a row of an entity `U` updates")]
    OverlayRetry { detail: String },

    #[error("chooses second argument must be `Entity.column`, got '{got}'\n  hint: write `chooses(DraftResponse, OfficeAction.amendment)` or `chooses(DraftResponse, OfficeAction.amendment, limited)`")]
    InvalidChoosesColumnRef { got: String },

    #[error("{place} takes a value as a bare token, not the quoted string \"{value}\"\n  hint: write `{rewrite}`; a quoted string is free text")]
    QuotedValue {
        place: String,
        value: String,
        rewrite: String,
    },

    #[error("chooses({usecase}, {entity}.{col}): '{col}' has no values an actor picks from\n  hint: {hint}")]
    ChoosesNotVariation {
        usecase: String,
        entity: String,
        col: String,
        hint: String,
    },

    #[error("chooses({usecase}, {entity}.{col}): '{col}' is a key column\n  hint: {hint}")]
    ChoosesKey {
        usecase: String,
        entity: String,
        col: String,
        hint: String,
    },

    #[error("condition {condition} reads given({entity}.{col}), and {usecase}, which it guards, takes no value for {entity}.{col}\n  hint: write `chooses({usecase}, {entity}.{col})` for the caller to give the value, or compare `{entity}.{col}` itself, the value before the step")]
    GivenNotTaken {
        condition: String,
        usecase: String,
        entity: String,
        col: String,
    },

    #[error("condition {condition} compares {entity}.{col} with the version the caller last saw, and {usecase} creates the row, chooses the version, or picks a value by the condition\n  hint: use the condition as `applies_to({condition}, {usecase})` on a use case that updates or deletes a stored {entity}, without `chooses({usecase}, {entity}.{col})`")]
    SeenVersionMisused {
        condition: String,
        usecase: String,
        entity: String,
        col: String,
    },

    #[error("{usecase} both chooses and sets {entity}.{col}\n  hint: keep `chooses({usecase}, {entity}.{col})` for the actor to pick the value, or `sets` to fix it, not both")]
    ChoosesAndSets {
        usecase: String,
        entity: String,
        col: String,
    },

    #[error("chooses({usecase}, {entity}.{col}) both lists values and picks any value\n  hint: list every value the actor may pick with `chooses({usecase}, {entity}.{col}, value)` lines, or keep the one value-less `chooses({usecase}, {entity}.{col})` for any value, not both")]
    ChoosesMixedForms {
        usecase: String,
        entity: String,
        col: String,
    },

    #[error("`chooses({usecase}, {entity}.{col}).when(...)` guards no value\n  hint: name the value the condition enables, `chooses({usecase}, {entity}.{col}, value).when(Cond)`; to guard the whole use case write `applies_to(Cond, {usecase})`")]
    ChoosesWhenWithoutValue {
        usecase: String,
        entity: String,
        col: String,
    },

    #[error("`sets({usecase}, {column} == {copied}).when(...)` guards a copy\n  hint: `.when` guards a literal value, `sets({usecase}, {column} == value).when(Cond)`; to guard the copy write `applies_to(Cond, {usecase})`")]
    SetsWhenOnCopy {
        usecase: String,
        column: String,
        copied: String,
    },

    #[error("`{statement}` cannot add to the column: {reason}\n  hint: a step leaves a number column at its own value plus or minus an amount with `sets(UseCase, Entity.column == Entity.column + k)` or `- k`: `k` an integer literal, on an `Int`, `Money` or `Decimal` column without `@null`, or `Other.column`, or one column plus or minus another with `sets(UseCase, Entity.column == Other.a + Other.b)`; every column there an `Int` without `@null`")]
    SetsOffsetUnsupported { statement: String, reason: String },

    #[error("`{statement}` cannot set the date: {reason}\n  hint: write `sets(UseCase, Entity.column == now)`, or move a date by a length of time: `now + days(14)`, `Entity.column + hours(4)`, `Other.column - minutes(10)`")]
    SetsDateUnsupported { statement: String, reason: String },

    #[error("`{pred}(...).when(...)` must name one condition, once\n  hint: declare `condition Name \"...\"` with `holds(Name, Entity.column == value)` and write `.when(Name)`; to guard every step of the use case write `applies_to(Name, UseCase)` instead")]
    WhenRequiresCondition { pred: String },

    #[error("condition '{condition}' guards `{pred}({subject}, ...)` with `.when({condition})` but has no `holds` body to guard with\n  hint: write `holds({condition}, Entity.column == value)`; a condition linked by `combines` only documents a variation or state model and cannot guard")]
    WhenConditionWithoutBody {
        pred: String,
        /// The use case of a `transitions` arm or a `chooses` value, or the entity of a rule.
        subject: String,
        condition: String,
    },

    #[error("{pred}({usecase}, {child}, {parent}) follows no key: no relate makes {parent} the parent of {child}\n  hint: declare `relate({child}, {parent}, N:1).optional()`; a `{pred}` names the child first, so swap the two if the key runs the other way")]
    LinkWithoutKey {
        pred: String,
        usecase: String,
        child: String,
        parent: String,
    },

    #[error("{statement} follows the key `{role}`, which is not `.optional()`: a {child} always has its {parent}, so it is never unlinked\n  hint: add `.optional()` to the relate so a {child} can be without its {parent}; a {child} that always has one is moved with `relinks`, and linked by the use case that creates it when that use case writes the {parent}")]
    LinkOnMandatoryKey {
        /// `links(UC, Child, Parent)` or `unlinks(..)`.
        statement: String,
        child: String,
        parent: String,
        role: String,
    },

    #[error("{statement} follows the key `{role}`, which `{first}` of the same use case already follows\n  hint: a use case states one of `links`, `relinks`, `unlinks` per key; give the other to a second use case")]
    ConflictingLinks {
        /// The second statement, `unlinks(UC, Child, Parent)`.
        statement: String,
        role: String,
        /// The first statement on the key.
        first: String,
    },

    #[error("`{pred}(...).when({got})` does not name a condition\n  hint: {hint}")]
    RuleWhenArg {
        pred: String,
        got: String,
        hint: String,
    },

    #[error("`{pred}(...).when({condition})` cannot read condition '{condition}': {reason}\n  hint: {fix}")]
    RuleWhenConditionScope {
        pred: String,
        condition: String,
        reason: String,
        fix: String,
    },

    #[error("transitions column '{col}' on entity '{entity}' must be an inline Enum column\n  hint: lifecycle transitions bind an inline Enum status/lifecycle column; a column typed by a variation is an attribute and has no lifecycle")]
    TransitionsColumnNotEnum { entity: String, col: String },

    #[error("invalid bool value: column '{col}' set to '{value}'; expected `true` or `false`")]
    InvalidBoolValue { col: String, value: String },

    #[error("null/present effect on non-nullable column '{col}'\n  hint: only @null columns accept `null`/`present`")]
    NullOnNonNullable { col: String },

    #[error("effect on non-state column '{col}' (type {col_type}): a `sets` value is an enum variant, `true`/`false`, `null`/`present` on a @null column, or an integer literal on an Int, Money, Decimal, Date, or DateTime column\n  hint: a Date or DateTime value is a point on the `now` clock (0..5), so write `sets(UC, E.{col} == 3)`; a String column holds no state unless it is @null")]
    EffectOnNonStateColumn { col: String, col_type: String },

    #[error("PostgreSQL type name '{name}' is not valid in sets(...); use `present` for a non-null nullable value\n  hint: declare display/storage types with entity annotations or DBML export inference")]
    PgTypeNameInSets { name: String },

    #[error("sets({usecase}, ...) sets nothing: the second argument must be `Entity.column == value` or `Entity.column == Source.column`\n  hint: write `sets({usecase}, {entity}.status == paid)` to set a value, `sets({usecase}, {entity}.kind == Parent.kind)` to copy one, or `drives({usecase}, {entity}.stock < selling, true)` to drive a comparison true or false")]
    SetsNoEffect { usecase: String, entity: String },

    #[error("sets(..., {target} == {copied}) cannot copy: the columns {reason}\n  hint: copy between columns of one Enum, one variation, Bool, Int-typed (Int, Money, Decimal) or Date-typed (Date, DateTime) columns; a nullable source needs a nullable target")]
    SetsCopyMismatch {
        /// `Entity.column (Type)` of the target.
        target: String,
        /// `Entity.column (Type)` of the source.
        copied: String,
        reason: String,
    },

    #[error("drives({usecase}, ...) drives nothing: the second argument must be a comparison on `Entity.column` and the third `true` or `false`\n  hint: write `drives({usecase}, {entity}.stock < selling, true)`, or `sets({usecase}, {entity}.status == paid)` to set a value")]
    DrivesNoEffect { usecase: String, entity: String },

    #[error("drives(..., {col} == {value}, false) is invalid: a value equality driven false names no value to leave\n  hint: write `sets(..., Entity.{col} == other)` with the value the use case leaves; `drives` with `false` is for a comparison such as `stock < selling`")]
    DrivesFalseOnEquals { col: String, value: String },

    #[error("unknown effect value '{value}' for column '{col}': not an enum variant, bool, null/present, or integer\n  hint: see the allowed value vocabulary in the docs")]
    UnknownEffectValue { col: String, value: String },

    #[error("comparison left-hand side must be a column reference, got a literal or `now`\n  hint: write `col < other_col` or `col < 0`")]
    ComparisonLhsMustBeColumn,

    #[error("order comparison operator '{op}' cannot be applied to column '{col}' of type {col_type}\n  hint: only Int, Money, Decimal, Date, DateTime columns support <, >, <=, >=; use == or != for other types")]
    ComparisonOpNotOrdered {
        col: String,
        col_type: String,
        op: String,
    },

    #[error("comparison type mismatch: column '{lhs}' ({lhs_type}) and '{rhs}' ({rhs_type}) are not comparable\n  hint: both sides must be in the same type category (numeric or temporal)")]
    ComparisonTypeMismatch {
        lhs: String,
        lhs_type: String,
        rhs: String,
        rhs_type: String,
    },

    #[error("right-hand side column '{col}' not found in entity '{entity}'\n  hint: check the column name in the entity definition")]
    ComparisonRhsColumnUnknown { entity: String, col: String },

    #[error("'{rhs}' is not a value of column '{col}' ({allowed}), and a bare right-hand side of '{col}' is a value\n  hint: write `{qualified}` to compare columns")]
    ComparisonRhsNotAValue {
        col: String,
        rhs: String,
        allowed: String,
        qualified: String,
    },

    #[error("'{value}' is not a value of column '{col}'\n  hint: `in` and `not in` take values of '{col}': {allowed}")]
    SetValueNotAValue {
        col: String,
        value: String,
        allowed: String,
    },

    #[error(
        "value '{value}' appears twice in the set of column '{col}'\n  hint: list each value once"
    )]
    DuplicateSetValue { col: String, value: String },

    #[error("`in` / `not in` needs a column with a fixed set of values, but '{col}' has type {col_type}\n  hint: use it on an Enum, variation, Bool, Int, Money, Decimal, or @null column; compare other columns with `==`, `!=`, `<`, or `>`")]
    SetColumnNotEnumerable { col: String, col_type: String },

    #[error("{pred}(..., {col} in (...)) is invalid: a use case leaves one value, not a set\n  hint: write `sets(UseCase, Entity.{col} == value)`; `in` and `not in` belong in rules, `holds`, `after`, `@check`, and `property`")]
    EffectMembership { pred: String, col: String },

    #[error(
        "comparison with `now` requires a Date or DateTime column, but '{col}' has type {col_type}"
    )]
    ComparisonNowRequiresTemporal { col: String, col_type: String },

    #[error("invalid integer literal '{lit}' in comparison right-hand side")]
    ComparisonInvalidIntLit { lit: String },

    #[error("cross-entity constraint column '{column}' needs an entity qualifier\n  hint: write `{example}` so the target entity is explicit")]
    CrossConstraintColumnNeedsEntity { column: String, example: String },

    #[error("usecase '{usecase}' requires permission '{permission}', but no actor performs the use case or its containing BUC\n  hint: add `performs(SomeActor, {usecase})`, add `performs(SomeActor, SomeBuc)` where `contains(SomeBuc, {usecase})`, or, if the system runs it, start it with `triggers(Timer, {usecase})` or `triggers(Event, {usecase})`")]
    UseCasePermissionNoActor { usecase: String, permission: String },

    #[error("usecase '{usecase}' requires permission '{permission}', but none of its actors ({actors}) has that permission\n  hint: add `has_permission(SomeActor, {permission})` for an actor that performs this use case path")]
    UseCasePermissionNotHeld {
        usecase: String,
        permission: String,
        actors: String,
    },

    #[error("api '{api}' requires permission '{permission}', but invoking usecase '{usecase}' has no actor path\n  hint: add a performer for the use case or containing BUC, or, if the system runs it, start it with `triggers(Timer, {usecase})` or `triggers(Event, {usecase})`")]
    ApiPermissionNoActor {
        api: String,
        permission: String,
        usecase: String,
    },

    #[error("api '{api}' requires permission '{permission}', but invoking usecase '{usecase}' is performed by actors ({actors}) without that permission\n  hint: add `has_permission(SomeActor, {permission})` for an actor on this invocation path or split the API boundary")]
    ApiPermissionNotHeld {
        api: String,
        permission: String,
        usecase: String,
        actors: String,
    },

    #[error("actor '{actor}' is missing permission '{permission}' required by {required_by}\n  hint: add `has_permission({actor}, {permission})`, narrow the actor's `performs` path, or relax the UC/API requirement if it is too strict{through_buc}")]
    ActorPermissionMissing {
        actor: String,
        permission: String,
        required_by: String,
        /// Empty, or why `performs(Actor, Buc)` makes the actor perform the requiring use
        /// cases and how to name only the use cases or steps it takes part in.
        through_buc: String,
    },

    #[error("actor '{actor}' has permission '{permission}', but no performed usecase or invoked API path currently requires it\n  hint: remove `has_permission({actor}, {permission})`, add the missing `requires_permission` on the operation that needs it, or keep it as an intentional out-of-model grant")]
    ActorPermissionExcess { actor: String, permission: String },

    #[error("event '{event}' is never raised by any use case\n  hint: add `raises(usecase::Foo, event::{event})` in the relevant BUC file")]
    EventNeverRaised { event: String },

    #[error("event '{event}' is raised but triggers no use case or BUC\n  hint: add `triggers(event::{event}, SomeUseCase)` or `triggers(event::{event}, SomeBuc)` to connect this event; use `outbox(event::{event})` if it is intentionally published outside this model, or delete it if nothing consumes it (a use case drives `transitions` directly)")]
    EventNeverConsumed { event: String },

    #[error("event '{event}' triggers use case '{usecase}' which belongs to no BUC\n  hint: add `contains(someBuc, usecase::{usecase})` to include the triggered use case in a BUC")]
    TriggeredUseCaseUnreachable { event: String, usecase: String },

    #[error("timer '{timer}' triggers use case '{usecase}' which belongs to no BUC\n  hint: add `contains(someBuc, usecase::{usecase})` to include the scheduled use case in a BUC")]
    TimerTriggeredUseCaseUnreachable { timer: String, usecase: String },

    #[error("api '{api}' is declared but never invoked by any use case\n  hint: add `invokes(usecase::Foo, api::{api})` in the relevant BUC file")]
    ApiNeverInvoked { api: String },

    #[error("api '{api}' is invoked but operates no entity\n  hint: add `creates/updates/reads(api::{api}, SomeEntity)` to give the API work to do")]
    ApiInvokedButNoEntity { api: String },

    #[error("api '{api}' belongs to multiple systems ({systems})\n  hint: an API should belong to exactly one system boundary")]
    ApiInMultipleSystems { api: String, systems: String },

    #[error("entity '{entity}' is operated by APIs in multiple systems ({systems})\n  hint: split ownership or coordinate access through use cases instead of sharing the entity")]
    EntityInMultipleSystems { entity: String, systems: String },

    #[error("entity '{entity}' is explicitly owned by multiple systems ({systems})\n  hint: keep `owns(System, Entity)` singular, or split the entity into separate owned concepts")]
    EntityOwnedByMultipleSystems { entity: String, systems: String },

    #[error("system '{system}' owns entity '{entity}', but no API in that system operates it\n  hint: add an API operation such as `reads(SomeApi, {entity})`, or keep the ownership as a deliberate future boundary")]
    OwnedEntityWithoutApiOperation { system: String, entity: String },

    #[error("api '{api}' in system '{api_system}' operates entity '{entity}' owned by system(s) {owner_systems}\n  hint: move the API under the owning system, add coordination, or revise `owns` if the declared ownership is wrong")]
    ApiOperatesEntityOutsideOwner {
        api: String,
        api_system: String,
        entity: String,
        owner_systems: String,
    },

    #[error("relation crosses system boundary without use case coordination: entity '{from}' in system '{from_system}' relates to entity '{to}' in system '{to_system}'\n  hint: add `coordinates(SomeUseCase, {from}, {to})` and invoke APIs on both system sides")]
    CrossSystemEntityRelation {
        from: String,
        from_system: String,
        to: String,
        to_system: String,
    },

    #[error("usecase '{usecase}' coordinates '{from}' and '{to}', but this pair is not a relation crossing two derived system boundaries\n  hint: use `coordinates` only for entity relations that cross system boundaries")]
    CoordinationNotCrossSystem {
        usecase: String,
        from: String,
        to: String,
    },

    #[error("usecase '{usecase}' coordinates entity '{entity}' in system '{system}', but invokes no API in that system operating the entity\n  hint: add `invokes({usecase}, SomeApi)` where `contains({system}, SomeApi)` and the API reads or writes '{entity}'")]
    CoordinationMissingApi {
        usecase: String,
        entity: String,
        system: String,
    },

    #[error("usecase '{usecase}' writes entities of several parties: {parties}\n  hint: split the use case so each party writes only its own rows, or add `coordinates({usecase}, A, B)` with an entity of each party when one step must write both")]
    UseCaseWritesAcrossParties { usecase: String, parties: String },

    #[error("invalid temporal property '{id}': {message}\n  hint: use always/eventually/leads_to/stable/precedes, or unchanged over stored columns, with ==/!= or Int comparisons (<,>,<=,>=) over entity columns, combining with and / or / not (`/\\` `\\/` `~` remain aliases)")]
    InvalidTemporalProperty { id: String, message: String },

    #[error("property {property}: no single entity owns column {column}\n  hint: name the entity, as in `Order.{column}`, and check the column is declared on it")]
    UnresolvedPropertyColumn { property: String, column: String },

    #[error("unknown predicate '{name}'\n  hint: check spelling; known predicates include performs, reads, sets, transitions, forbidden, …")]
    UnknownPredicate { name: String },

    #[error(
        "predicate '{name}' expects {expected} argument(s), got {got}\n  hint: {}",
        arity_hint(name)
    )]
    WrongArity {
        name: String,
        expected: String,
        got: usize,
    },

    #[error("duplicate column '{col}' on {kind} '{id}'\n  hint: each column/field name must be unique within the declaration")]
    DuplicateColumn {
        kind: String,
        id: String,
        col: String,
    },

    #[error("`.fair(...)` on property '{id}' must name one or more use cases, each once, in a single `.fair`\n  hint: write `.fair(UseCaseA, UseCaseB)`; each listed use case is weakly fair per instance it acts on")]
    FairRequiresUseCases { id: String },

    #[error("property '{id}' is `{form}(...)`, a safety property, and `.fair(...)` cannot change its verdict\n  hint: drop `.fair(...)`; fairness only rules out runs that starve a use case, which matters for `eventually` and `leads_to`")]
    FairOnSafetyProperty { id: String, form: String },

    #[error("property '{id}' is `can_reach(...)`, which asks whether some path reaches its goal, and `.fair(...)` cannot change its verdict\n  hint: drop `.fair(...)`; reachability needs no fairness, which only rules out runs, and `can_reach` asks whether one exists")]
    FairOnReachProperty { id: String },

    #[error("property '{id}' is `{form}(...)`, which has no goal a deleted row can meet, so `.present()` cannot change its verdict\n  hint: drop `.present()`; it applies to `eventually` and `leads_to`. `always`, `stable`, `unchanged` and `precedes` speak only of present rows, and `can_reach` already asks for the row present along the path")]
    PresentOnNonGoalProperty { id: String, form: String },

    #[error("`.present()` on property '{id}' takes no arguments and is written once\n  hint: write `.present()`; it asks the goal for a present row")]
    PresentRequiresNoArguments { id: String },

    #[error("duplicate temporal property id '{id}'\n  hint: each `property` declaration must have a unique id")]
    DuplicateProperty { id: String },

    #[error("unknown chain method '.{name}' on predicate '{pred}'\n  hint: {hint}")]
    UnknownChainMethod {
        pred: String,
        name: String,
        hint: String,
    },

    #[error("ExposesChainInvalid: `.{chain}` does not apply to {kind} '{id}'\n  hint: {hint}")]
    ExposesChainInvalid {
        chain: String,
        kind: String,
        id: String,
        hint: String,
    },

    #[error("ExposesCallerInvalid: `.caller({args})` on use case '{usecase}' names no caller kind\n  hint: write `.caller(actor)`, `.caller(system)`, or `.caller(any)`")]
    ExposesCallerInvalid { usecase: String, args: String },

    #[error("DuplicateExposure: {kind} '{id}' is already exposed\n  hint: one `exposes` line per element; put its chain methods on the first line and delete this one")]
    DuplicateExposure { kind: String, id: String },

    #[error("PublishedEntityMutated: '{entity}' is published {mode}, so `{predicate}` is not allowed on it\n  hint: {hint}")]
    PublishedEntityMutated {
        entity: String,
        mode: String,
        predicate: String,
        hint: String,
    },

    #[error("PublishedEntityReadByOwner: the owner reads published entity '{entity}' through `{predicate}`; it only writes what it publishes\n  hint: read the internal entity it projects, and write '{entity}' from the use case that changes it")]
    PublishedEntityReadByOwner { entity: String, predicate: String },

    #[error("PublishedEntityKeysInternal: `relate` joins published entity '{entity}' to internal entity '{other}'\n  hint: a published entity keys only to another published entity; publish '{other}' as well, or drop the relate")]
    PublishedEntityKeysInternal { entity: String, other: String },

    #[error("PublishedNotInSourceTx: '{usecase}' writes published entity '{entity}' outside the transaction of an internal change\n  hint: a published row is written in the transaction of the internal change it reports; {hint}")]
    PublishedNotInSourceTx {
        usecase: String,
        entity: String,
        hint: String,
    },

    #[error("InternalEntityExposed: entity '{entity}' is exposed without a publish mode\n  hint: an internal entity is never exposed; publish a projection instead: `entity {entity}View \"...\" {{ ... }}` written by the owner, then `exposes({system}, {entity}View).upsert()` or `.append()`")]
    InternalEntityExposed { system: String, entity: String },

    #[error("PublishedEntityNeverWritten: no use case writes published entity '{entity}'\n  hint: add `creates`, `writes`, or `sets` on '{entity}' from the use case whose internal change it reports")]
    PublishedEntityNeverWritten { entity: String },

    #[error("SharedEntityAlsoExposed: '{system}' shares entity '{entity}', which is already published {mode}\n  hint: an entity has one role; other models reference '{entity}' through its `exposes` line, so delete this `shares` line")]
    SharedEntityAlsoExposed {
        system: String,
        entity: String,
        mode: String,
    },

    #[error("SharedInternalEntity: '{system}' shares internal entity '{entity}' with other models\n  hint: every use of '{entity}' in another model is a `DirectEntityReference` warning there; publish a projection with `exposes({system}, ...).upsert()` when you can, then delete this line")]
    SharedInternalEntity { system: String, entity: String },

    #[error("{message}\n  hint: {hint}")]
    LintFinding {
        rule: &'static str,
        message: String,
        hint: String,
    },
}

#[derive(Debug)]
pub struct Diagnostic {
    pub error: RdraError,
    pub is_warning: bool,
    pub location: Option<crate::location::LocatedSpan>,
}

/// Hint for `TypeMismatch`: an event passed where `transitions`, `sets`, or `drives` now takes a use case
/// names the migration; every other mismatch keeps the generic hint.
/// For an unknown column that has a key's name: a relate's generated columns are for the SQL
/// schema, so a rule reads a key only once the entity declares it.
fn generated_key_hint(col: &str) -> String {
    match col.ends_with("_id") {
        true => format!(
            "; a rule reads a key that `relate` makes once the entity declares it and the relate adopts it with `.key({col})`"
        ),
        false => String::new(),
    }
}

fn arity_hint(name: &str) -> &'static str {
    match name {
        "holds" => "holds(C, ...) needs a comparison or an entity after the condition, on an entity the guarded use case writes; `.none(...)` and `.has(...)` count the rows linked to that entity's row, so they cannot stand alone: write `holds(C, Order).none(Line)`",
        _ => "check the predicate signature in the language reference",
    }
}

/// What a `relate` option takes, for `RelateOptionArguments`.
fn relate_option_takes(method: &str) -> &'static str {
    match method {
        "key" => "one or more names of the child's columns",
        "references" => "one or more names of the parent's columns",
        "on_delete" | "on_update" => "one action",
        _ => "one name",
    }
}

/// What a `.same`, `.below` or `.above` looks like in full.
fn peer_hint(method: &str) -> &'static str {
    match method {
        "same" => "`holds(Cond, Follow).none(Follow).same(follower_id, followee_id)`: no other Follow row holds the values of the body's row in these columns",
        "above" => "`holds(Cond, Bid).none(Bid).same(listing_id).above(amount)`: no other Bid row of the listing holds a higher amount than the body's row",
        _ => "`holds(Cond, Entry.status == waiting).none(Entry.status == waiting).same(queue_id).below(ticket)`: no other waiting Entry row of the queue holds a lower ticket than the body's row",
    }
}

/// How to write a `relate` option, for `RelateOptionArguments`.
fn relate_option_hint(method: &str) -> &'static str {
    match method {
        "key" => "write `.key(order_ref)`: one child column per parent key column, in order; nothing reads an expression or a dotted name there",
        "references" => "write `.references(sku)`: a unique set of the parent's columns; nothing reads an expression or a dotted name there",
        "on_delete" | "on_update" => "write one of cascade, restrict, set_null, set_default, no_action, as in `.on_delete(cascade)`; nothing reads a second argument",
        _ => "write `.role(ship_to)`: the key's role, which names its columns `ship_to_id`; nothing reads a second argument, an expression or a dotted name",
    }
}

fn type_mismatch_hint(pred: &str, id: &str, actual: &str) -> String {
    if actual == "event" && matches!(pred, "transitions" | "sets" | "drives") {
        let event = id.strip_prefix("event::").unwrap_or(id);
        format!(
            "`{pred}` takes the use case that drives the change, not an event; name the use case that raises `{event}`, or run `scripts/migrate-phase3.py` to rewrite the model"
        )
    } else {
        "check that you are passing the right element type".to_string()
    }
}

impl Diagnostic {
    pub fn error(e: RdraError) -> Self {
        Self {
            error: e,
            is_warning: false,
            location: None,
        }
    }

    pub fn warning(e: RdraError) -> Self {
        Self {
            error: e,
            is_warning: true,
            location: None,
        }
    }

    pub fn error_at(e: RdraError, location: crate::location::LocatedSpan) -> Self {
        Self {
            error: e,
            is_warning: false,
            location: Some(location),
        }
    }

    /// An error at a fact's site, which a synthesized fact may not have.
    pub fn error_at_opt(e: RdraError, location: Option<crate::location::LocatedSpan>) -> Self {
        Self {
            error: e,
            is_warning: false,
            location,
        }
    }

    pub fn warning_at(e: RdraError, location: crate::location::LocatedSpan) -> Self {
        Self {
            error: e,
            is_warning: true,
            location: Some(location),
        }
    }
}
