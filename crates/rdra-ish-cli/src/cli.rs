use clap::builder::{PossibleValue, TypedValueParser};
use clap::error::ErrorKind;
use clap::{Arg, Args, Command, Parser, Subcommand, ValueEnum};
use rdra_ish_core::lifecycle::Caps;
use rdra_ish_core::memory::{MemoryPool, MemorySize};
use std::ffi::OsStr;
use std::marker::PhantomData;
use std::path::PathBuf;

/// Parses a `ValueEnum`, and answers a value the CLI no longer accepts with what to use
/// instead rather than clap's generic "invalid value".
#[derive(Clone)]
pub(crate) struct WithRemoved<E> {
    /// Each removed value with the hint that follows "is no longer supported;".
    removed: &'static [(&'static str, &'static str)],
    values: PhantomData<E>,
}

impl<E> WithRemoved<E> {
    pub(crate) const fn new(removed: &'static [(&'static str, &'static str)]) -> Self {
        Self {
            removed,
            values: PhantomData,
        }
    }
}

impl<E: ValueEnum + Clone + Send + Sync + 'static> TypedValueParser for WithRemoved<E> {
    type Value = E;

    fn parse_ref(&self, cmd: &Command, arg: Option<&Arg>, value: &OsStr) -> Result<E, clap::Error> {
        let removed = value
            .to_str()
            .and_then(|value| self.removed.iter().find(|(name, _)| *name == value));
        if let Some((name, hint)) = removed {
            let flag = arg.and_then(Arg::get_long).unwrap_or_default();
            return Err(clap::Error::raw(
                ErrorKind::InvalidValue,
                format!("`--{flag} {name}` is no longer supported; {hint}\n"),
            )
            .with_cmd(cmd));
        }
        clap::builder::EnumValueParser::<E>::new().parse_ref(cmd, arg, value)
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        Some(Box::new(
            E::value_variants()
                .iter()
                .filter_map(ValueEnum::to_possible_value),
        ))
    }
}

const MERMAID_ONLY: &str = "rdra-ish writes Mermaid only (`.mmd`). Drop `--format` (Mermaid is the default) or pass `--format mermaid`; to get an image, render the `.mmd` with `mmdc` or hand it to a tool that draws Mermaid";

const REMOVED_FORMATS: &[(&str, &str)] = &[
    ("puml", MERMAID_ONLY),
    ("svg", MERMAID_ONLY),
    ("png", MERMAID_ONLY),
];

const REMOVED_DIAGRAM_KINDS: &[(&str, &str)] = &[
    (
        "boundaryless-graph",
        "use `--kind rdra`, which draws the same elements and relations in the RDRA layers; narrow it with `--node-kind` / `--edge-kind`",
    ),
    (
        "business-area",
        "use `csv --kind business-inputs`, which lists the same inferred actor input fields per use case",
    ),
    (
        "technical-area",
        "use `csv --kind api-matrix` for the API x entity CRUD, or `--kind rdra --node-kind system --node-kind api --node-kind entity`",
    ),
    (
        "event-flow",
        "use `--kind event`, which draws the same raises and triggers links; the transitions a triggered use case drives are in `--kind state`",
    ),
    (
        "diff",
        "write `--kind rdra` for both models and compare the two `.mmd` files with `diff` or `git diff`",
    ),
];

/// What replaced the TypeScript state unions of `export` and `states`.
const TS_STATE_TYPES: &str = "use `rdra-ish codegen <INPUTS> --lang ts -o <FILE>.ts`: its state types give one `type` per value of the lifecycle column, narrowed by the model's rules";

const REMOVED_EXPORT_KINDS: &[(&str, &str)] = &[
    ("plantuml-er", "use `--kind mermaid-er` (writes `er.mmd`)"),
    ("typescript-states", TS_STATE_TYPES),
    ("type-script-states", TS_STATE_TYPES),
];

const REMOVED_STATES_FORMATS: &[(&str, &str)] = &[
    ("typescript", TS_STATE_TYPES),
    ("type-script", TS_STATE_TYPES),
];

#[derive(ValueEnum, Clone)]
pub(crate) enum ListKind {
    Actor,
    Entity,
    Requirement,
    Adr,
    AdrImpact,
    Goal,
    Nfr,
    Quality,
    Constraint,
    Buc,
    Flow,
    Step,
    Usecase,
    Field,
    System,
    Api,
    Dto,
    Variation,
    Screen,
    Event,
    Timer,
    Condition,
    /// Business rules: every constraint predicate and condition, with its label, formula and site
    Rule,
    /// Permission x callable UC/API list
    PermissionCallables,
    /// Actor x permission assignment audit inferred from UC/API requirements
    ActorPermissionAudit,
    /// Business-side input candidates inferred from BUC/use-case CRUD and API paths
    #[value(alias = "actor-inputs")]
    BusinessInputs,
    /// Actors and external systems by BUC (ordered by business): how each takes part, as a table
    BucRoles,
    /// State transitions: entity, column, from, to, use case, guards, actors and site, one per row
    Transition,
    /// Screen transitions: each `navigates`, with its screens, `.via` use case, BUCs and site, one per row
    ScreenTransition,
    /// Writes: each create, update, delete, set, transition, choose, drive and link, one per row
    Effect,
    /// Event flow: each `raises` and `triggers`, with the event or timer and what it connects, one per row
    EventFlow,
    /// Flow steps: each step of a flow, with its actors, covered elements and edges, one per row
    FlowStep,
    /// Enumerated values: each value of each `Enum` or variation column, one per row
    Value,
    /// The published surface (`exposes` and `shares`) as canonical text; takes no `--format`
    Surface,
}

#[derive(ValueEnum, Clone, Copy)]
pub(crate) enum NextFormat {
    Text,
    Json,
}

#[derive(ValueEnum, Clone, Copy)]
pub(crate) enum CsvFormat {
    Csv,
    Markdown,
}

#[derive(ValueEnum, Clone)]
pub(crate) enum ListFormat {
    Table,
    Json,
    Csv,
    /// A Markdown table, to paste into a design doc or a PRD.
    Markdown,
}

#[derive(Parser)]
#[command(name = "rdra-ish", about = "RDRA DSL compiler", version)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Commands,
}

#[derive(Subcommand)]
pub(crate) enum Commands {
    /// Type-check the model, run the consistency checks, and explore the lifecycle (writes no file)
    Check {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Treat permission / access consistency gaps as errors (exit 1)
        #[arg(long)]
        strict: bool,
        /// Treat a deprecated form (a `DeprecatedSyntax` warning) as an error (exit 1)
        #[arg(long)]
        deny_deprecated: bool,
        #[command(flatten)]
        caps: CapArgs,
        /// After a clean check, drop each guard (a condition applied to a use case, or the
        /// `.when` conditions of one column's arms) in turn, explore again the rules whose cone
        /// keeps the use case, and print on stdout which rules each guard protects
        #[arg(long)]
        guards: bool,
        /// Also check the service code `[code]` in rdra.toml names: `fresh` (the default) that
        /// the generated files are what the model generates, `build` that the probe compiles,
        /// `run` that the conformance test passes. Only `build` and `run` start a compiler
        #[arg(long, value_name = "LEVEL", num_args = 0..=1, require_equals = true, default_missing_value = "fresh")]
        code: Option<CodeLevel>,
        /// With `--code=run`: fail when the conformance traces are not complete (a BFS
        /// stopped at `conformance_states`, so refused calls are left out), when calls reached
        /// the unimplemented port, or when the HTTP check ran no call of an API; without it, a
        /// warning
        #[arg(long, requires = "code")]
        deny_incomplete: bool,
        /// With `--code=run`: after the run passes, run it again on this many mutant traces
        /// of each kind (default 1), each wrong at one row, and fail when one passes; 0 runs
        /// none
        #[arg(long, value_name = "N", requires = "code")]
        mutants: Option<usize>,
        /// With `--code=run`: the seed that picks the mutant traces (default 0)
        #[arg(long, value_name = "SEED", requires = "code")]
        mutant_seed: Option<u64>,
        /// [experimental] With `--code=run`: run the model-based property test on N generated
        /// cases (default: `pbt_cases` of the table, else 200), and require every table to have
        /// one. Without it, the tables that set `pbt` run theirs anyway; a failing case is
        /// replayed through the model, which says whether the service or the generator is wrong
        #[arg(long, value_name = "N", num_args = 0..=1, require_equals = true, value_parser = clap::value_parser!(u32).range(1..), conflicts_with = "no_pbt")]
        pbt: Option<Option<u32>>,
        /// With `--code=run`: skip the property tests the tables' `pbt` name
        #[arg(long)]
        no_pbt: bool,
        /// With `--code=run`: the seed of the generated cases (default: `pbt_seed` of the
        /// table, else 0); the run prints it
        #[arg(long, value_name = "SEED", conflicts_with = "no_pbt")]
        pbt_seed: Option<u32>,
        #[command(flatten)]
        bounds: BoundsArgs,
        #[command(flatten)]
        scope: ScopeArgs,
    },
    /// Generate a Mermaid diagram (.mmd)
    Diagram(DiagramArgs),
    /// Generate CSV
    Csv {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// CSV kind: actor, entity, matrix, api, api-matrix, screen-constraints, permission-callables, actor-permission-audit, or business-inputs
        #[arg(long, default_value = "entity")]
        kind: CsvKind,
        /// Output format: csv, or markdown for a table to paste into a document (writes <out>.<kind>.md)
        #[arg(long, default_value = "csv")]
        format: CsvFormat,
        #[arg(short, long, default_value = "out")]
        out: PathBuf,
    },
    /// List elements in human-readable form
    List {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Element kind to list: actor, entity, requirement, adr, adr-impact, goal, nfr, quality, constraint, buc, flow, step, usecase, field, system, api, dto, variation, screen, event, timer, condition, rule, permission-callables, actor-permission-audit, business-inputs, buc-roles, transition, screen-transition, effect, event-flow, flow-step, value, or surface
        #[arg(long, default_value = "actor")]
        kind: ListKind,
        /// Output format: table, json, csv, or markdown
        #[arg(long, default_value = "table")]
        format: ListFormat,
    },
    /// Audit model coverage and review readiness
    Lint {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output format: table, json, csv, or markdown
        #[arg(long, default_value = "table")]
        format: ListFormat,
    },
    /// Show the incremental modeling stage of each BUC, and what the next stage asks for
    Next {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Show only these BUCs (by id); repeatable
        #[arg(long)]
        buc: Vec<String>,
        /// Output format: text or json
        #[arg(long, default_value = "text")]
        format: NextFormat,
    },
    /// Print the .rdra files the inputs load, one per line, in load order
    Files {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
    /// Run the language server over stdin and stdout (the same server as `rdra-ish-lsp`)
    Lsp,
    /// Format RDRA DSL source files
    Fmt {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Rewrite files in place
        #[arg(long)]
        write: bool,
        /// Exit with status 1 when any file is not formatted
        #[arg(long)]
        check: bool,
    },
    /// Export machine-readable or review artifacts
    Export {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Export kind: openapi, asyncapi, dbml, sql, json-schema, mermaid-er, or tla
        #[arg(long, default_value = "openapi", value_parser = WithRemoved::<ExportKind>::new(REMOVED_EXPORT_KINDS))]
        kind: ExportKind,
        #[arg(short, long, default_value = "out")]
        out: PathBuf,
        /// TLA+ multi-instance `InstanceCount` (export --kind tla / verify only)
        #[arg(long, default_value_t = 2)]
        instance_count: u32,
        /// One entity's slot count in place of --instance-count, as Loan=4; repeatable
        /// (export --kind tla only). Default: `instances` under [verify] in rdra.toml
        #[arg(long, value_name = "ENTITY=N")]
        instances: Vec<crate::export::InstanceOverride>,
        /// TLA+ `IntRange == 0..N` upper bound (export --kind tla / verify only)
        #[arg(long, default_value_t = 5)]
        int_range_max: u32,
        /// SQL dialect (export --kind sql only)
        #[arg(long, default_value = "postgres")]
        dialect: SqlDialect,
    },
    /// Print the model's domain types as TypeScript, Rust, or Go code for an agent to finish.
    /// The state, row, and id types, value sets, and scalars are covered by the
    /// compatibility contract; the rest is experimental and may change in any release
    Codegen {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Language: ts, rust, or go (required but with --code or --format json)
        #[arg(long)]
        lang: Option<CodegenLang>,
        /// Output format: code, or json for the contract as data (types, states, use cases,
        /// functions, and obligations with their model locations)
        #[arg(long, default_value = "code")]
        format: CodegenFormat,
        /// With --format json: keep use cases reachable from this BUC; repeatable
        #[arg(long, value_name = "ID")]
        buc: Vec<String>,
        /// With --format json: keep this use case; repeatable
        #[arg(long, value_name = "ID")]
        usecase: Vec<String>,
        /// With --format json: keep this entity and the use cases that access it; repeatable
        #[arg(long, value_name = "ID")]
        entity: Vec<String>,
        /// With --format json: keep this event's raisers and downstream use cases; repeatable
        #[arg(long, value_name = "ID")]
        event: Vec<String>,
        /// Write every file `[code.<lang>]` in rdra.toml names (the domain code, its
        /// traces, and the probe), with paths and sites relative to rdra.toml's directory
        #[arg(long, conflicts_with_all = ["lang", "out", "check", "conformance", "format", "package", "allow_failing", "buc", "usecase", "entity", "event"])]
        code: bool,
        /// Write only the probe of each `[code.<lang>]` table that names one: the file that
        /// states the service implements every use case's contract (`check --code=build`)
        #[arg(long, conflicts_with_all = ["lang", "out", "check", "conformance", "format", "package", "allow_failing", "code", "buc", "usecase", "entity", "event"])]
        probe: bool,
        /// Write to this file instead of stdout
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Go package name (--lang go only)
        #[arg(long, default_value = "domain")]
        package: String,
        /// Generate even when `check` reports errors: the state types then narrow no column,
        /// and each error is listed as an obligation the model does not meet
        #[arg(long)]
        allow_failing: bool,
        /// Also print the conformance port and harness, and write to
        /// this file the traces the harness drives a finished service along
        #[arg(long, value_name = "FILE")]
        conformance: Option<PathBuf>,
        /// The states the BFS of each cone of the traces, the part of the model behind one or more
        /// use cases, explores at most (with --conformance)
        #[arg(long, value_name = "N", default_value_t = rdra_ish_emit::codegen::conformance::DEFAULT_STATES, requires = "conformance")]
        conformance_states: usize,
        /// --lang ts only: leave out the brand of the state types, a symbol only the module can
        /// name, so code outside it can build a state from an object literal
        #[arg(long, conflicts_with = "code")]
        no_seal: bool,
        /// The default since v6.0.0; accepted so that a command written before it runs
        #[arg(long, hide = true, conflicts_with_all = ["code", "no_seal"])]
        seal: bool,
        /// Generate again with the same options and compare with FILE instead of printing:
        /// exit 1 with a short summary on stderr when it differs (file edited, model changed,
        /// or generator changed)
        /// With --conformance, the traces in that file are compared too, by hash
        #[arg(long, value_name = "FILE", conflicts_with = "out")]
        check: Option<PathBuf>,
        /// [experimental] --lang rust only: also write to DIR a Verus crate (`verus DIR/main.rs`)
        /// with the model as spec, a contract per function, and a verified port, so a modified
        /// core is checked against the verified model for any number of rows. The ordinary
        /// output does not change. Covers Enum, Bool and key columns, conditions with
        /// quantifiers and counts, creates and deletes; refuses other models with the reasons
        #[arg(long, value_name = "DIR", conflicts_with_all = ["code", "probe", "check", "conformance"])]
        verus: Option<PathBuf>,
        /// [experimental] With --conformance: print the black-box model adapter in place of
        /// the domain code: plain data of the model's state and calls, the `ModelAdapter`
        /// interface a service implements over its own code, and the harness that drives it
        /// along the traces. It uses no type of the domain code
        #[arg(long, requires = "conformance", conflicts_with_all = ["code", "probe", "verus", "seal", "no_seal"])]
        adapter: bool,
        /// [experimental] --lang ts, rust or go with --conformance and -o: also write to FILE a
        /// model-based property test (docs/design/pbt-conformance.md), for fast-check in
        /// TypeScript, for proptest with proptest-state-machine in Rust (a module beside the
        /// domain module, `#[cfg(test)] mod`, which reads it as `super::<stem of -o>`), for
        /// pgregory.net/rapid in Go (a `_test.go` file in a `<pkg>_test` package under the
        /// go.mod). The model is the generated core over an in-memory store; the test runs the
        /// traces, then generated calls with several rows per entity, each checked by the
        /// harness. For ts and rust, FILE goes
        /// in the directory of -o. The domain code does not change
        #[arg(long, value_name = "FILE", requires_all = ["conformance", "out"], conflicts_with_all = ["code", "probe", "verus", "seal", "no_seal", "adapter", "check"])]
        pbt: Option<PathBuf>,
        /// [experimental] Replay CASE (`-` for stdin), a case in the traces format such as the
        /// counterexample the --pbt test prints, through the model's step relation at as many
        /// rows per entity as it names, and say whom a service that fails it points at: the
        /// service (the model agrees with every step; exit 0), the generated core or the model
        /// port's store (the model disagrees with a step; exit 1), or neither (the case is
        /// outside the model; exit 1). The last line is `verdict: service|core|outside`
        #[arg(long, value_name = "CASE", conflicts_with_all = ["lang", "code", "probe", "out", "check", "conformance", "seal", "no_seal", "verus", "adapter", "pbt", "allow_failing", "buc", "usecase", "entity", "event"])]
        replay: Option<PathBuf>,
        /// Generate nothing: write a `[code.<lang>]` table to rdra.toml (a new one beside the
        /// model where there is none) with a path for each file --code writes, and print what to
        /// run next. Refuses a table that is there, and paths that hold a file
        #[arg(long, value_name = "LANG", conflicts_with_all = ["lang", "code", "probe", "out", "check", "conformance", "seal", "no_seal", "verus", "adapter", "pbt", "replay", "allow_failing", "format", "package", "buc", "usecase", "entity", "event"])]
        init: Option<CodegenLang>,
        /// With --init: the directory of the service, which holds its Cargo.toml, go.mod or
        /// package.json. Default: the nearest one from the model's directory up
        #[arg(long, value_name = "DIR", requires = "init")]
        into: Option<PathBuf>,
    },
    /// Check that the model refines the model its `refines(...)` block names: every initial
    /// state maps to an initial state of that model, and every reachable step to a step of the
    /// use case it maps to, or, for a stutter, to no change; then report the refined model's
    /// state rules and `after` assertions that hold there as holding of this model read
    /// through the mapping (docs/theory/refinement.md)
    Refines {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Cap on the states of the search of this model; a search past it decides nothing.
        /// Default: none
        #[arg(long)]
        max_states: Option<usize>,
        /// End the run as failed once its process holds more memory than this, such as 4GiB
        /// or 512MiB. Default: `memory` under [check] in rdra.toml, else no limit
        #[arg(long, value_name = "SIZE")]
        memory: Option<MemorySize>,
        /// Both models are built at these bounds; each entity of the refined model gets the
        /// slots of the entity it is mapped from
        #[command(flatten)]
        bounds: BoundsArgs,
        /// Skip the transfer: after a passing check, `refines` decides the refined model's
        /// state rules and `after` assertions by its own search and reports those that hold
        /// of this model read through the mapping (R2, R3a)
        #[arg(long)]
        no_transfer: bool,
        /// The z3 binary that proves the block's `.invariant(...)` for any number of rows;
        /// `RDRA_Z3` sets it when the flag is absent, else `z3` on PATH. Without z3 the
        /// invariant is checked at these bounds only
        #[arg(long, value_name = "PATH")]
        z3: Option<PathBuf>,
        /// Check the block's `.invariant(...)` at these bounds only, on its states enumerated
        /// without a search, even where z3 is available
        #[arg(long)]
        bounded: bool,
        /// For a model with an `overlays(...)` block: print the lower model it stands for as
        /// plain `.rdra` (the app model's items and the overlay's, one model) followed by the
        /// `refines(...)` block with the whole mapping written out, and exit 0 without
        /// checking. Saved beside the overlay, the output gives the overlay's verdict
        #[arg(long)]
        print_elaborated: bool,
    },
    /// Derive reachable state patterns per entity or screen (aggregated across BUCs)
    States {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output format: table, csv, or json
        #[arg(long, default_value = "table", value_parser = WithRemoved::<StatesFormat>::new(REMOVED_STATES_FORMATS))]
        format: StatesFormat,
        #[command(flatten)]
        screen: ScreenStatesArgs,
        #[command(flatten)]
        caps: CapArgs,
        #[command(flatten)]
        bounds: BoundsArgs,
        #[command(flatten)]
        scope: ScopeArgs,
    },
    /// Formally verify every invariant, after-assert, and temporal property, natively; with
    /// --with-tlc TLC runs beside the native checker
    Verify {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output format: text or json. JSON reports cannot be combined with --plan
        #[arg(long, value_enum, default_value = "text")]
        format: VerifyFormat,
        /// Also run TLC on the same cones beside the native checker; a check the two decide
        /// differently fails the run (exit 1). Needs `tlc` on PATH or --tlc-jar
        #[arg(long)]
        with_tlc: bool,
        /// Removed: `--backend tlc` was a spelling of --with-tlc. Kept, hidden, so that passing
        /// it is a usage error that names its replacement
        #[arg(long, value_name = "BACKEND", hide = true, value_parser = removed_backend)]
        backend: Option<std::convert::Infallible>,
        /// Directory to write the generated TLA+/CFG modules and cones.txt to, for a TLC run
        /// by hand (without it, --with-tlc writes them to a temp dir)
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// TLA+ multi-instance `InstanceCount`
        #[arg(long, default_value_t = 2)]
        instance_count: u32,
        /// One entity's slot count in place of --instance-count, as Loan=4; repeatable.
        /// Default: `instances` under [verify] in rdra.toml
        #[arg(long, value_name = "ENTITY=N")]
        instances: Vec<crate::export::InstanceOverride>,
        /// TLA+ `IntRange == 0..N` upper bound
        #[arg(long, default_value_t = 5)]
        int_range_max: u32,
        /// Cap on each entity's distinct patterns in a run that builds an entity view, as
        /// `check` and `states` do. No run of `verify` builds one, so it stops none of them;
        /// kept for scripts that pass it. Default: 256
        #[arg(long)]
        max_patterns: Option<usize>,
        /// Cap on the joint states of every BFS run: each entity, safety, and property cone,
        /// and the whole-model run. A run past it is not decided. Default: none
        /// (--temporal-budget stops the whole-model run). Under --with-tlc the
        /// whole-model TLC run keeps a cap of 2097152 (2^21) without it
        #[arg(long)]
        max_states: Option<usize>,
        /// Seconds a temporal property's whole-model run gets when its cone does not decide
        /// it; past them the property is reported as not decided, unless the run had already
        /// found a counterexample
        #[arg(long, default_value_t = 300)]
        temporal_budget: u64,
        /// Treat a finding verify leaves undecided (a BFS cone stopped at the state cap or the
        /// work budget, a temporal property past `--temporal-budget`), or a check that holds at
        /// the bound alone (`AtBound_<name>`), as an error (exit 1)
        #[arg(long)]
        deny_undecided: bool,
        /// Compare the built system, and each exact cone, with the semantic reference: an
        /// interpreter of a subset of the language that reads the model without the builder.
        /// Each system of at most 20000 states in the subset is explored again by both, so
        /// the run costs about twice as much on those; a difference is a tool error. Every
        /// run already probes the first two steps
        #[arg(long)]
        certify: bool,
        /// Experimental. Decide each invariant and after-assert of a cone first on its havoc
        /// split: the side the checks read, with the rest of the cone reduced to its writes of
        /// what that side reads. A pass there is a pass on the cone; a violation there is
        /// decided on the cone. Temporal properties never use it
        #[arg(long)]
        havoc_split: bool,
        /// Check here every check of a model with a `refines(...)` block. Without it, a state
        /// rule or a temporal property without `.fair(...)` that is, read through the block's
        /// mapping, one of the refined model's checks is decided by the refinement when it
        /// holds at these bounds and the refined model's own search finds the check holding:
        /// it is printed `transferred: <name>: ok (by refinement: ...)` and not explored here
        /// (docs/theory/refinement.md, "Checks verify leaves to the refinement")
        #[arg(long)]
        no_refines_skip: bool,
        /// Run no proof: without this flag verify also tries to prove each state rule with z3
        /// (SMT inductive invariants) for any number of rows and every --int-range-max from L
        /// to M, the range the model builds at, and prints proved with that claim, unproved
        /// with a counterexample to induction, or out of scope per rule. Without z3 the run
        /// prints a note and skips the proof
        #[arg(long, conflicts_with_all = ["prove", "deny_unproved", "z3"])]
        no_prove: bool,
        /// Kept for scripts that pass it, as the proof runs by default; with it a missing z3
        /// is an error (exit 1), not a note
        #[arg(long)]
        prove: bool,
        /// Treat a rule the proof leaves unproved as an error (exit 1); a missing z3 is then
        /// an error too
        #[arg(long)]
        deny_unproved: bool,
        /// The z3 binary the proof runs; `RDRA_Z3` sets it when the flag is absent, else `z3`
        /// on PATH
        #[arg(long, value_name = "PATH")]
        z3: Option<PathBuf>,
        /// With --with-tlc, run TLC as `java -cp <path> tlc2.TLC` from `tla2tools.jar` instead
        /// of a `tlc` / `tlc2` launcher on PATH; `RDRA_TLC_JAR` sets it when the flag is absent
        #[arg(long, value_name = "PATH")]
        tlc_jar: Option<PathBuf>,
        /// With --with-tlc, run at most N TLC runs at once (the memory they share still bounds
        /// them); `RDRA_TLC_JOBS` sets it when the flag is absent. Default: as many as the
        /// cores and the memory allow
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        tlc_jobs: Option<u32>,
        /// With --with-tlc, give every TLC run N workers; `RDRA_TLC_WORKERS` sets it when the
        /// flag is absent. Default: by the states BFS counted, at most 8 unless memory bounds
        /// the runs
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        tlc_workers: Option<u32>,
        /// [experimental] With --with-tlc and -o, write the TLC launches verify would start to
        /// FILE as JSON and start no TLC: the native checker runs and prints as usual
        #[arg(long, value_name = "FILE")]
        plan: Option<PathBuf>,
        /// End the run as failed once its process holds more memory than this, such as 16GiB
        /// (G and GB also mean GiB). Under --with-tlc the process may hold half, and the TLC
        /// runs at once take no more `-Xmx` than the rest. Default: `memory` under [verify] in
        /// rdra.toml, else no limit, and 20GiB shared by TLC's runs
        #[arg(long, value_name = "SIZE")]
        memory: Option<MemorySize>,
        /// Removed: runs up to instance symmetry. Kept, hidden, so that passing it is a usage
        /// error that says so
        #[arg(long, value_name = "MODE", hide = true, value_parser = removed_symmetry)]
        symmetry: Option<std::convert::Infallible>,
        /// What the symbolic engine may spend on one cone before it leaves the cone to
        /// explicit BFS, in units of its own work, not of time. Raise it when a finding is not
        /// decided and its line names the work budget. Default: `work` under [verify] in
        /// rdra.toml, else 500000000 on a cone and 100000000 on the sub-lifecycle a reduction
        /// reads
        #[arg(long, value_name = "UNITS")]
        work: Option<rdra_ish_core::lifecycle::WorkBudget>,
        /// Check again, and keep no result. Without it a run whose source files, options,
        /// rdra-ish and z3 are those of an earlier one prints that run's result, with a
        /// `(cached)` note on stderr. A run with --with-tlc, -o or --certify always checks,
        /// and a result with anything undecided is never kept
        #[arg(long)]
        no_cache: bool,
        #[command(flatten)]
        scope: ScopeArgs,
    },
}

/// The size of the system `check` and `states` explore. The defaults are `Bounds::STATES`;
/// `verify` and `export --kind tla` default to two instances instead.
#[derive(Args)]
pub(crate) struct DiagramArgs {
    #[arg(required = true)]
    pub(crate) inputs: Vec<PathBuf>,
    /// Diagram kind: rdra, context, requirement, business, usecase, robustness, sequence, flow, screen,
    /// information, condition, er, state, or event
    #[arg(long, default_value = "rdra", value_parser = WithRemoved::<DiagramKind>::new(REMOVED_DIAGRAM_KINDS))]
    pub(crate) kind: DiagramKind,
    /// Write the review set under --out, a directory: the whole-model context, requirement,
    /// business, information, condition, er, screen, event, and state index diagrams, each
    /// BUC's usecase, robustness, flow, and sequence diagrams, and each entity's state
    /// models, as `<kind>.mmd` and `<kind>__<id>.mmd`. A diagram with nothing to draw is
    /// left out. --kind is not read. Not together with --buc, --usecase, --entity, --actor, --event,
    /// --node-kind, or --edge-kind.
    #[arg(long)]
    pub(crate) all: bool,
    /// Output format: mermaid, the only one (prints Mermaid text)
    #[arg(long, default_value = "mermaid", value_parser = WithRemoved::<OutputFormat>::new(REMOVED_FORMATS))]
    pub(crate) format: OutputFormat,
    /// Filter to one or more BUCs (by id); repeatable (e.g. --buc A --buc B).
    /// The union of scoped nodes across all specified BUCs is shown.
    /// Applies to all diagram kinds.
    #[arg(long)]
    pub(crate) buc: Vec<String>,
    /// Draw the event chains starting at these event IDs, including downstream triggers.
    /// Repeatable. Applies to all diagram kinds.
    #[arg(long)]
    pub(crate) event: Vec<String>,
    /// Draw only these use cases (by id); repeatable. Applies to --kind usecase, robustness, and
    /// sequence (which takes exactly one, or --buc or --event for a chain of use cases).
    /// One of --buc, --event, --usecase, --entity, and --actor at a time.
    #[arg(long)]
    pub(crate) usecase: Vec<String>,
    /// Draw by entity (by id); repeatable. --kind state: these entities' state models, every
    /// lifecycle column. --kind er and information: these entities and the ones a `relate`
    /// joins them to. --kind usecase and robustness: the use cases that read or write them.
    #[arg(long)]
    pub(crate) entity: Vec<String>,
    /// Draw the use cases these actors perform (by id); repeatable. Applies to --kind usecase
    /// and robustness.
    #[arg(long)]
    pub(crate) actor: Vec<String>,
    /// Filter graph diagrams to one or more node kinds; repeatable.
    /// Applies to --kind rdra.
    #[arg(long = "node-kind", alias = "kind-filter")]
    pub(crate) node_kind: Vec<String>,
    /// Filter graph diagrams to one or more edge/relation kinds; repeatable.
    /// Applies to --kind rdra.
    #[arg(long = "edge-kind", alias = "edge-filter")]
    pub(crate) edge_kind: Vec<String>,
    /// Open the text with a Mermaid `title`: the diagram's name and what it is scoped to. A
    /// renderer shows it; the `%%` header, which says the same, it drops.
    #[arg(long)]
    pub(crate) title: bool,
    /// Add a `凡例` box to a flowchart diagram: one node per node kind, in its colour.
    #[arg(long)]
    pub(crate) legend: bool,
    /// Write the Mermaid text to this file (`.mmd` is always the extension). Without it,
    /// the text goes to stdout. With --all, the directory the files go to.
    #[arg(short, long)]
    pub(crate) out: Option<PathBuf>,
}

#[derive(Args, Clone, Debug)]
pub(crate) struct BoundsArgs {
    /// Instances (slots) per entity
    #[arg(long, default_value_t = 1)]
    pub(crate) instance_count: u32,
    /// One entity's slot count in place of --instance-count, as Loan=4; repeatable.
    /// Default: `instances` under [check] in rdra.toml
    #[arg(long, value_name = "ENTITY=N")]
    pub(crate) instances: Vec<crate::export::InstanceOverride>,
    /// The Int domain is `0..=N`
    #[arg(long, default_value_t = 5)]
    pub(crate) int_range_max: u32,
}

/// The caps and the memory limit of `check` and `states`.
#[derive(Args, Clone, Debug)]
pub(crate) struct CapArgs {
    /// Cap on each entity's distinct patterns within one target cone; past it is a
    /// `PatternCapReached` error. Default: 2^(10 + 8 * (n - 1)) for n = --instance-count
    /// (1024 at one instance, 262144 at two)
    #[arg(long)]
    pub(crate) max_patterns: Option<usize>,
    /// Cap on the joint states of each target cone; a cone past it is a
    /// `StateCapReached` error. Default: none
    #[arg(long)]
    pub(crate) max_states: Option<usize>,
    /// End the run as failed once its process holds more memory than this, such as 4GiB or
    /// 512MiB (G and GB also mean GiB). Default: `memory` under [check] in rdra.toml, else
    /// no limit
    #[arg(long, value_name = "SIZE")]
    pub(crate) memory: Option<MemorySize>,
}

impl CapArgs {
    /// The BFS caps: the defaults for the largest slot count of `bounds`, each replaced by
    /// the flag given.
    pub(crate) fn caps(&self, bounds: &rdra_ish_core::lifecycle::Bounds) -> Caps {
        let default = Caps::for_instances(bounds.most().get().into());
        Caps::new(
            self.max_patterns.unwrap_or(default.patterns),
            self.max_states.unwrap_or(default.states),
        )
        .charged_to(MemoryPool::unlimited())
    }
}

impl BoundsArgs {
    /// The bounds the flags give, with `instances` under [check] in the manifest beneath
    /// them, checked against `model`.
    pub(crate) fn bounds(
        &self,
        model: &rdra_ish_core::SemanticModel,
        manifest: Option<&rdra_ish_core::project::Manifest>,
    ) -> anyhow::Result<rdra_ish_core::lifecycle::Bounds> {
        let flags = crate::export::checked_bounds(
            self.instance_count,
            self.int_range_max,
            &self.instances,
        )?;
        crate::export::model_bounds(flags, manifest.map(|m| &m.check.instances), "check", model)
    }
}

/// The part of the model `check`, `states`, and `verify` cover.
#[derive(Args, Clone, Debug, Default)]
pub(crate) struct ScopeArgs {
    /// Keep only the use cases reachable from this BUC (by id); repeatable. Whether a state is
    /// reachable, a use case runs, or an instance gets stuck is then not decided.
    #[arg(long)]
    pub(crate) buc: Vec<String>,
    /// Check only this entity's view and the invariants and after-asserts that read it (by
    /// id); repeatable. Build errors on entities no checked cone reads are deferred.
    #[arg(long)]
    pub(crate) entity: Vec<String>,
    /// Assume this use case never runs and leave it out (by id); repeatable. Unlike `--buc`,
    /// witnesses, deadlocks, and use cases that never run are still decided
    #[arg(long, value_name = "USECASE")]
    pub(crate) without_usecase: Vec<String>,
    /// Assume the use cases this BUC reaches, and no other BUC does, never run (by id);
    /// repeatable
    #[arg(long, value_name = "BUC")]
    pub(crate) without_buc: Vec<String>,
    /// Keep only the use cases this actor performs and those no actor performs (by id);
    /// repeatable. Every other use case is assumed never to run
    #[arg(long, value_name = "ACTOR")]
    pub(crate) actor: Vec<String>,
}

impl ScopeArgs {
    /// The scope these flags name, each id checked against the model.
    pub(crate) fn resolve(
        &self,
        model: &rdra_ish_core::SemanticModel,
    ) -> Result<rdra_ish_core::lifecycle::Scope, rdra_ish_core::lifecycle::UnknownId> {
        rdra_ish_core::lifecycle::Scope::parse(model, &self.buc, &self.entity)?.without(
            model,
            &rdra_ish_core::lifecycle::Without {
                usecases: &self.without_usecase,
                bucs: &self.without_buc,
                actors: &self.actor,
            },
        )
    }
}

/// The removed `verify --backend`: every value is a usage error, and `tlc` names the flag
/// that replaced it.
fn removed_backend(value: &str) -> Result<std::convert::Infallible, String> {
    Err(if value == "tlc" {
        "`--backend tlc` is no longer supported; use `--with-tlc`, which runs TLC beside the native checker (without it, verify runs the native checker alone)".to_string()
    } else {
        "`--backend` is no longer supported; verify runs the native checker, and `--with-tlc` runs TLC beside it".to_string()
    })
}

/// The removed `verify --symmetry`: every value is a usage error.
fn removed_symmetry(_: &str) -> Result<std::convert::Infallible, String> {
    Err("`--symmetry` is no longer supported; drop it: verify runs as `--symmetry never` did, and the symbolic engine decides large cones".to_string())
}

#[derive(ValueEnum, Clone)]
pub(crate) enum DiagramKind {
    /// RDRA layered graph mapped onto the original RDRA-style structure
    Rdra,
    /// システムコンテキスト: the system with the actors who use it and the external
    /// systems it exchanges events with
    Context,
    /// 要求モデル: the goals, the requirements that achieve them, and the BUCs they
    /// motivate; out-of-scope requirements apart
    Requirement,
    /// 業務の流れ図: each business with its BUCs, and a BUC-to-BUC hand-off edge labelled
    /// with the event that passes it
    Business,
    /// UC複合図: each use case with its actors, screens, information, events, external
    /// systems, timers, conditions, and state transitions
    Usecase,
    /// ロバストネス図: ICONIX boundary / control / entity of each use case, drawn actor ->
    /// boundary -> control -> entity
    Robustness,
    /// シーケンス図: one use case in order, from the starter through the guards, the entity
    /// writes, and the events it raises. Takes one --usecase, or --buc for the BUC's use
    /// cases one after another, or --event for an event chain in causal order
    Sequence,
    /// 業務フロー: each flow with its steps in order, their branches, exceptions, and
    /// repeats, what each step covers, and a lane per actor when steps are performed
    Flow,
    /// 画面遷移図: each screen, a solid edge for each `navigates` labelled with its `.via`
    /// use case, and a dashed 業務上の順番 edge for the order a business flow uses the
    /// screens in, one actor's lane at a time, where no `navigates` is declared
    Screen,
    /// 情報モデル: the entities with their relate links, state models, and variations,
    /// without columns
    Information,
    /// バリエーション・条件: each condition with the variations and state models it combines
    /// and what it applies to, and each variation with its values
    Condition,
    /// ER図: the entities with their columns, keys, and the cardinality of each `relate`
    Er,
    /// 状態モデル: each state model with its states and the use case of each transition;
    /// without --entity or --buc, an index of the state models
    State,
    /// System-to-system event links: UC / ExtSystem --raises--> Event --triggers--> UC / BUC /
    /// ExtSystem, and Timer --triggers--> UC / BUC
    Event,
}

#[derive(ValueEnum, Clone)]
pub(crate) enum OutputFormat {
    Mermaid,
}

#[derive(ValueEnum, Clone)]
pub(crate) enum StatesFormat {
    Table,
    Csv,
    Json,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VerifyFormat {
    Text,
    Json,
}

#[derive(Args, Clone, Debug, Default)]
pub(crate) struct ScreenStatesArgs {
    /// Project reachable states and actions for this screen ID; repeatable
    #[arg(long, value_name = "ID", conflicts_with_all = ["screens", "entity"])]
    pub(crate) screen: Vec<String>,
    /// Project reachable states and actions for all declared screens
    #[arg(long, conflicts_with = "entity")]
    pub(crate) screens: bool,
}

/// How far `check --code` goes (docs/design/code-check.md).
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CodeLevel {
    /// The generated files are what the model generates now; no compiler runs
    Fresh,
    /// `fresh`, then the probe compiles with the language's build command
    Build,
    /// `build`, then the service runs the model's calls, and the tests of your functions run
    Run,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodegenFormat {
    /// The code in --lang
    Code,
    /// The contract as data: types, states, use cases, functions, obligations
    Json,
}

#[derive(ValueEnum, Clone, Copy)]
pub(crate) enum CodegenLang {
    #[value(name = "ts", alias = "typescript")]
    Ts,
    Rust,
    Go,
}

#[derive(ValueEnum, Clone)]
pub(crate) enum ExportKind {
    Openapi,
    Asyncapi,
    Dbml,
    /// SQL DDL: tables, keys, indexes, and CHECK constraints from entity-local rules
    Sql,
    JsonSchema,
    MermaidEr,
    /// TLA+ / TLC specification (writes companion `.cfg` next to `.tla`)
    Tla,
}

#[derive(ValueEnum, Clone, Copy)]
pub(crate) enum SqlDialect {
    Postgres,
    Sqlite,
}

impl SqlDialect {
    pub(crate) fn dialect(self) -> rdra_ish_emit::sql::Dialect {
        match self {
            SqlDialect::Postgres => rdra_ish_emit::sql::Dialect::Postgres,
            SqlDialect::Sqlite => rdra_ish_emit::sql::Dialect::Sqlite,
        }
    }
}

#[derive(ValueEnum, Clone)]
pub(crate) enum CsvKind {
    Actor,
    Entity,
    Matrix,
    /// API list (id, label)
    Api,
    /// API x Entity CRUD matrix
    ApiMatrix,
    /// Screen x UC/API permission/medium constraints
    ScreenConstraints,
    /// Permission x callable UC/API list
    PermissionCallables,
    /// Actor x permission assignment audit inferred from UC/API requirements
    ActorPermissionAudit,
    /// Business-side input candidates inferred from BUC/use-case CRUD and API paths
    #[value(alias = "actor-inputs")]
    BusinessInputs,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn check_and_states_pattern_cap_follows_the_instance_count_and_the_state_cap_is_given_only() {
        fn caps(args: &[&str]) -> (usize, usize) {
            let mut argv = vec!["rdra-ish", args[0], "m.rdra"];
            argv.extend_from_slice(&args[1..]);
            let (bounds, caps) = match Cli::try_parse_from(argv).unwrap().command {
                Commands::Check { bounds, caps, .. } | Commands::States { bounds, caps, .. } => {
                    (bounds, caps)
                }
                _ => panic!("expected check or states"),
            };
            let bounds = crate::export::checked_bounds(
                bounds.instance_count,
                bounds.int_range_max,
                &bounds.instances,
            )
            .unwrap();
            let caps = caps.caps(&bounds);
            (caps.patterns, caps.states)
        }
        for command in ["check", "states"] {
            assert_eq!(caps(&[command]), (1 << 10, usize::MAX));
            assert_eq!(
                caps(&[command, "--instance-count", "2"]),
                (1 << 18, usize::MAX)
            );
            assert_eq!(
                caps(&[command, "--instance-count", "3"]),
                (1 << 26, usize::MAX)
            );
            assert_eq!(
                caps(&[command, "--instance-count", "2", "--max-patterns", "7"]),
                (7, usize::MAX)
            );
            assert_eq!(
                caps(&[command, "--instance-count", "2", "--max-states", "9"]),
                (1 << 18, 9)
            );
            assert_eq!(
                caps(&[command, "--instance-count", "255"]),
                (usize::MAX, usize::MAX)
            );
            // The largest per-entity count sets the pattern cap.
            assert_eq!(
                caps(&[command, "--instances", "Loan=3", "--instances", "Member=2"]),
                (1 << 26, usize::MAX)
            );
        }
    }

    #[test]
    fn parses_changed_subcommands_and_options() {
        let cli = Cli::try_parse_from([
            "rdra-ish",
            "diagram",
            "sample.rdra",
            "--kind",
            "rdra",
            "--format",
            "mermaid",
            "--buc",
            "BucScheduling",
            "--node-kind",
            "usecase",
            "--edge-kind",
            "invokes",
            "--out",
            "out.mmd",
        ])
        .unwrap();

        match cli.command {
            Commands::Diagram(DiagramArgs {
                inputs,
                kind,
                format,
                buc,
                usecase,
                entity,
                node_kind,
                edge_kind,
                out,
                ..
            }) => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(usecase.is_empty());
                assert!(entity.is_empty());
                assert!(matches!(kind, DiagramKind::Rdra));
                assert!(matches!(format, OutputFormat::Mermaid));
                assert_eq!(buc, vec!["BucScheduling"]);
                assert_eq!(node_kind, vec!["usecase"]);
                assert_eq!(edge_kind, vec!["invokes"]);
                assert_eq!(out, Some(PathBuf::from("out.mmd")));
            }
            _ => panic!("expected diagram command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "list",
            "sample.rdra",
            "--kind",
            "requirement",
            "--format",
            "json",
        ])
        .unwrap();

        match cli.command {
            Commands::List {
                inputs,
                kind,
                format,
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(kind, ListKind::Requirement));
                assert!(matches!(format, ListFormat::Json));
            }
            _ => panic!("expected list command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "list",
            "sample.rdra",
            "--kind",
            "adr-impact",
            "--format",
            "csv",
        ])
        .unwrap();

        match cli.command {
            Commands::List {
                inputs,
                kind,
                format,
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(kind, ListKind::AdrImpact));
                assert!(matches!(format, ListFormat::Csv));
            }
            _ => panic!("expected list command"),
        }

        let cli =
            Cli::try_parse_from(["rdra-ish", "lint", "sample.rdra", "--format", "csv"]).unwrap();

        match cli.command {
            Commands::Lint { inputs, format } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(format, ListFormat::Csv));
            }
            _ => panic!("expected lint command"),
        }

        let cli = Cli::try_parse_from(["rdra-ish", "fmt", "sample.rdra", "--write"]).unwrap();

        match cli.command {
            Commands::Fmt {
                inputs,
                write,
                check,
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(write);
                assert!(!check);
            }
            _ => panic!("expected fmt command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "list",
            "sample.rdra",
            "--kind",
            "actor-inputs",
            "--format",
            "json",
        ])
        .unwrap();

        match cli.command {
            Commands::List {
                inputs,
                kind,
                format,
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(kind, ListKind::BusinessInputs));
                assert!(matches!(format, ListFormat::Json));
            }
            _ => panic!("expected list command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "csv",
            "sample.rdra",
            "--kind",
            "business-inputs",
            "--out",
            "inputs.csv",
        ])
        .unwrap();

        match cli.command {
            Commands::Csv {
                inputs, kind, out, ..
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(kind, CsvKind::BusinessInputs));
                assert_eq!(out, PathBuf::from("inputs.csv"));
            }
            _ => panic!("expected csv command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "export",
            "sample.rdra",
            "--kind",
            "dbml",
            "--out",
            "schema.dbml",
        ])
        .unwrap();

        match cli.command {
            Commands::Export {
                inputs, kind, out, ..
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(kind, ExportKind::Dbml));
                assert_eq!(out, PathBuf::from("schema.dbml"));
            }
            _ => panic!("expected export command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "export",
            "sample.rdra",
            "--kind",
            "sql",
            "--dialect",
            "sqlite",
        ])
        .unwrap();

        match cli.command {
            Commands::Export { kind, dialect, .. } => {
                assert!(matches!(kind, ExportKind::Sql));
                assert!(matches!(dialect, SqlDialect::Sqlite));
            }
            _ => panic!("expected export command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "export",
            "sample.rdra",
            "--kind",
            "asyncapi",
            "--out",
            "events.json",
        ])
        .unwrap();

        match cli.command {
            Commands::Export {
                inputs, kind, out, ..
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(kind, ExportKind::Asyncapi));
                assert_eq!(out, PathBuf::from("events.json"));
            }
            _ => panic!("expected export command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "export",
            "sample.rdra",
            "--kind",
            "json-schema",
            "--out",
            "schemas.json",
        ])
        .unwrap();

        match cli.command {
            Commands::Export {
                inputs,
                kind,
                out,
                instance_count,
                int_range_max,
                ..
            } => {
                assert_eq!(inputs, vec![PathBuf::from("sample.rdra")]);
                assert!(matches!(kind, ExportKind::JsonSchema));
                assert_eq!(out, PathBuf::from("schemas.json"));
                assert_eq!(instance_count, 2);
                assert_eq!(int_range_max, 5);
            }
            _ => panic!("expected export command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "export",
            "sample.rdra",
            "--kind",
            "mermaid-er",
            "--out",
            "er.mmd",
        ])
        .unwrap();

        match cli.command {
            Commands::Export { kind, out, .. } => {
                assert!(matches!(kind, ExportKind::MermaidEr));
                assert_eq!(out, PathBuf::from("er.mmd"));
            }
            _ => panic!("expected export command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "export",
            "sample.rdra",
            "--kind",
            "tla",
            "--out",
            "/tmp/rdra-tla",
            "--instance-count",
            "3",
            "--int-range-max",
            "9",
        ])
        .unwrap();

        match cli.command {
            Commands::Export {
                kind,
                instance_count,
                int_range_max,
                ..
            } => {
                assert!(matches!(kind, ExportKind::Tla));
                assert_eq!(instance_count, 3);
                assert_eq!(int_range_max, 9);
            }
            _ => panic!("expected export command"),
        }

        let cli = Cli::try_parse_from([
            "rdra-ish",
            "verify",
            "sample.rdra",
            "--with-tlc",
            "--instance-count",
            "4",
            "--int-range-max",
            "7",
        ])
        .unwrap();

        match cli.command {
            Commands::Verify {
                instance_count,
                int_range_max,
                ..
            } => {
                assert_eq!(instance_count, 4);
                assert_eq!(int_range_max, 7);
            }
            _ => panic!("expected verify command"),
        }
    }

    fn parse_error(args: &[&str]) -> String {
        match Cli::try_parse_from(args) {
            Ok(_) => panic!("{args:?} parsed"),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn removed_plantuml_values_name_their_replacement() {
        for format in ["puml", "svg", "png"] {
            let message = parse_error(&["rdra-ish", "diagram", "m.rdra", "--format", format]);
            assert!(
                message.contains(&format!("`--format {format}` is no longer supported"))
                    && message.contains("`--format mermaid`"),
                "{message}"
            );
        }
        let message = parse_error(&["rdra-ish", "export", "m.rdra", "--kind", "plantuml-er"]);
        assert!(
            message.contains("`--kind plantuml-er` is no longer supported")
                && message.contains("`--kind mermaid-er`"),
            "{message}"
        );
    }

    #[test]
    fn removed_diagram_kinds_name_their_replacement() {
        for (kind, replacement) in [
            ("boundaryless-graph", "`--kind rdra`"),
            ("business-area", "`csv --kind business-inputs`"),
            ("technical-area", "`csv --kind api-matrix`"),
            ("diff", "`git diff`"),
            ("event-flow", "`--kind event`"),
        ] {
            let message = parse_error(&["rdra-ish", "diagram", "m.rdra", "--kind", kind]);
            assert!(
                message.contains(&format!("`--kind {kind}` is no longer supported"))
                    && message.contains(replacement),
                "{message}"
            );
        }
        let message = parse_error(&["rdra-ish", "export", "m.rdra", "--kind", "plantuml-er"]);
        assert!(
            message.contains("`--kind plantuml-er` is no longer supported")
                && message.contains("`--kind mermaid-er`"),
            "{message}"
        );
    }

    #[test]
    fn removed_typescript_state_unions_name_codegen() {
        for args in [
            [
                "rdra-ish",
                "export",
                "m.rdra",
                "--kind",
                "typescript-states",
            ],
            [
                "rdra-ish",
                "export",
                "m.rdra",
                "--kind",
                "type-script-states",
            ],
            ["rdra-ish", "states", "m.rdra", "--format", "typescript"],
            ["rdra-ish", "states", "m.rdra", "--format", "type-script"],
        ] {
            let message = parse_error(&args);
            assert!(
                message.contains(&format!("`{} {}` is no longer supported", args[3], args[4]))
                    && message.contains("`rdra-ish codegen <INPUTS> --lang ts -o <FILE>.ts`"),
                "{message}"
            );
        }
    }

    #[test]
    fn removed_backend_names_with_tlc() {
        let message = parse_error(&["rdra-ish", "verify", "m.rdra", "--backend", "tlc"]);
        assert!(
            message.contains("`--backend tlc` is no longer supported")
                && message.contains("`--with-tlc`"),
            "{message}"
        );
        let message = parse_error(&["rdra-ish", "verify", "m.rdra", "--backend", "native"]);
        assert!(
            message.contains("`--backend` is no longer supported")
                && message.contains("`--with-tlc`"),
            "{message}"
        );
    }

    #[test]
    fn removed_symmetry_is_an_error_at_any_value() {
        for mode in ["never", "always", "auto"] {
            let message = parse_error(&["rdra-ish", "verify", "m.rdra", "--symmetry", mode]);
            assert!(
                message.contains("`--symmetry` is no longer supported; drop it"),
                "{message}"
            );
        }
    }

    #[test]
    fn an_unknown_value_keeps_the_generic_error() {
        let message = parse_error(&["rdra-ish", "diagram", "m.rdra", "--format", "gif"]);
        assert!(message.contains("invalid value 'gif'"), "{message}");
        assert!(message.contains("[possible values: mermaid]"), "{message}");
    }
}
