//! A reference interpreter for the builder (claim I1 of docs/theory/claims.md).
//!
//! The native checker and TLC both read the one `TransitionSystem` the builder makes, so a
//! fault in the builder moves both and TLC agreement cannot see it (a value past a byte that
//! wraps in `T` is such a fault; claim N2). `crate::semref` reads a subset of the language
//! from the `SemanticModel` on its own and explores it by brute force; this harness compares
//! what it finds with the native checker's run of the whole model (no cone, no reduction, no
//! symmetry) through `TransitionSystem::certify`, the comparison `verify --certify` makes:
//! the initial states, the reachable states, the labelled edges, the rules the system holds,
//! and which of them some reachable state breaks. `plants.rs` plants builder faults for the
//! probe of every build, `certify` and the check of printed traces to catch.
//!
//! The comparison (`lifecycle/refcheck.rs`) decodes each native state through `Domain`'s
//! documented encoding (null first, then the declared values, an Int `k` as `k` or `k + 1`
//! past a null), never through the builder's tables. A model outside the subset, or one the
//! builder refuses, is skipped
//! with its reason, and each test asserts how many systems it compared, so that a subset
//! that shrinks cannot pass by skipping.
//!
//! `RDRA_REF_SEED=<n>` prints the source of random model `n` (`gen.rs`); a sweep prints the
//! source of the first model that disagrees.

mod deep;
mod gen;
mod per;
mod plants;
mod proofs;
mod refines;

use std::collections::BTreeMap;
use std::num::NonZeroU8;

use super::{repo_root, Bounds, Scope, TransitionSystem};
use crate::analysis::build_model;
use crate::lifecycle::diag::Severity;
use crate::lifecycle::{Certified as Outcome, CERTIFY_STATES as MOST_STATES};
use crate::model::SemanticModel;
use crate::semref::RefModel;
use rdra_ish_syntax::parse;

/// The model `src` builds, if it parses and builds without an error.
fn try_model(src: &str) -> Option<SemanticModel> {
    let (ast, errors) = parse(src);
    if !errors.is_empty() {
        return None;
    }
    let (model, diags) = build_model(&ast);
    diags.iter().all(|d| d.is_warning).then_some(model)
}

/// The builder's system at `bounds` against the reference (`TransitionSystem::certify`, the
/// comparison `verify --certify` makes): skipped with the reason when the model is outside
/// the subset, the build refuses it, or it has a clock.
fn compare(model: &SemanticModel, bounds: &Bounds) -> Outcome {
    let int_max = i64::from(bounds.int_max);
    let slots = |id: &str| usize::from(bounds.of(id).get());
    if let Err(why) = RefModel::read(model, slots, int_max) {
        return Outcome::Skipped(why);
    }
    let built = TransitionSystem::build(model, bounds.clone(), &Scope::ALL);
    if let Some(d) = built
        .diags
        .iter()
        .find(|d| d.diag.severity() == Severity::Error)
    {
        return Outcome::Skipped(format!("the build refuses it: {}", d.diag.name(&[])));
    }
    let ts = built.ts;
    if ts.now().is_some() {
        return Outcome::Skipped("now".into());
    }
    if ts.reference().is_none() {
        return Outcome::Differs(vec!["the build attached no reference".into()]);
    }
    ts.certify(ts.reference_graph(MOST_STATES).as_ref(), false, MOST_STATES)
}

/// What a sweep compared, skipped, and found different.
#[derive(Default)]
struct Tally {
    systems: usize,
    states: usize,
    edges: usize,
    rules: usize,
    violated: usize,
    /// Per reason, how many were skipped and the first of them.
    skipped: BTreeMap<String, (usize, String)>,
    /// How many runs differ, and the differences.
    differed: usize,
    wrong: Vec<String>,
}

impl Tally {
    fn add(&mut self, name: &str, bounds: &Bounds, outcome: Outcome) {
        match outcome {
            Outcome::Skipped(why) => self.skip(why, name),
            Outcome::Compared {
                states,
                edges,
                rules,
                violated,
            } => {
                self.systems += 1;
                self.states += states;
                self.edges += edges;
                self.rules += rules;
                self.violated += violated;
            }
            Outcome::Differs(ws) => {
                self.differed += 1;
                let at = format!(
                    "{name} at {} instances{}, int max {}",
                    bounds.instances,
                    bounds.per_entity_note(),
                    bounds.int_max
                );
                self.wrong
                    .extend(ws.into_iter().map(|w| format!("{at}: {w}")));
            }
        }
    }

    fn skip(&mut self, why: String, name: &str) {
        let entry = self.skipped.entry(why).or_insert((0, name.to_string()));
        entry.0 += 1;
    }

    /// At least one system compared, and each of `given` runs compared, skipped with its
    /// reason, or found different: none left out without a word.
    fn holds_every_run(&self, given: usize) {
        assert!(self.systems >= 1, "the shard compares no system");
        let skipped: usize = self.skipped.values().map(|(n, _)| n).sum();
        assert_eq!(
            self.systems + skipped + self.differed,
            given,
            "a run was neither compared nor skipped with its reason"
        );
    }

    fn report(&self, what: &str) {
        eprintln!(
            "{what}: {} systems compared ({} states, {} edges, {} rules, {} violated)",
            self.systems, self.states, self.edges, self.rules, self.violated
        );
        for (why, (n, first)) in &self.skipped {
            eprintln!("  skipped {n}: {why} (first: {first})");
        }
        assert!(
            self.wrong.is_empty(),
            "{what}: {} disagreement(s) with the reference interpreter:\n{}",
            self.wrong.len(),
            self.wrong.join("\n")
        );
    }
}

fn bounds(n: u8, int_max: u8) -> Bounds {
    Bounds::uniform(NonZeroU8::new(n).expect("n > 0"), int_max)
}

/// `b` with the least `int_max`, up to three more, that every constant of `models` is within
/// (D2): the Lean model of a column's numbers is `0..=intMax`. `b` where none is.
fn holding_constants(b: &Bounds, models: &[&SemanticModel]) -> Bounds {
    let holds =
        |m: u8| (models.iter()).all(|model| TransitionSystem::numbers_of(model, m).is_run());
    let int_max = (b.int_max..=b.int_max.saturating_add(3)).find(|m| holds(*m));
    Bounds {
        int_max: int_max.unwrap_or(b.int_max),
        ..b.clone()
    }
}

/// Every corpus case and formal-verification sample.
fn corpus() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for dir in [
        "crates/rdra-ish-cli/tests/engine_corpus",
        "samples/formal-verification",
    ] {
        let mut paths: Vec<_> = std::fs::read_dir(repo_root().join(dir))
            .expect("a model directory")
            .map(|entry| entry.expect("an entry").path())
            .filter(|p| p.extension().is_some_and(|x| x == "rdra"))
            .collect();
        paths.sort();
        for path in paths {
            let src = std::fs::read_to_string(&path).expect("a model");
            let name = path
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            out.push((name, src));
        }
    }
    out
}

/// The bounds of each corpus run: a case at one of them.
fn corpus_bounds() -> [Bounds; 3] {
    [bounds(1, 5), bounds(2, 5), bounds(2, 2)]
}

/// The key a corpus run is sharded by (`super::in_shard`): the case's file name and the index
/// of its bound, so that the runs of a large case spread over shards and every run keeps its
/// shard whatever cases are added.
fn run_key(name: &str, b: usize) -> String {
    format!("{name}@{b}")
}

/// The corpus runs (a case and an index into `corpus_bounds`) the shards leave to
/// `the_builder_agrees_with_the_reference_on_the_whole_corpus`, on main only
/// (.config/nextest.toml): each takes about 1.7 s in a debug build here and 8 s on the
/// runner, so a shard that holds one passes the 8 s line of the slow list on its own.
const MAIN_ONLY: [(&str, usize); 2] = [
    ("cone_rise_param_on_a_stub.rdra", 1),
    ("cone_rise_param_on_a_stub.rdra", 2),
];

/// Every corpus run: the case and its name, and the index of its bound in `corpus_bounds`.
fn corpus_runs(cases: &[(String, String)]) -> impl Iterator<Item = (&(String, String), usize)> {
    cases
        .iter()
        .flat_map(|case| (0..corpus_bounds().len()).map(move |b| (case, b)))
}

/// Whether `MAIN_ONLY` holds the run of `name` at bound `b`.
fn main_only(name: &str, b: usize) -> bool {
    MAIN_ONLY.contains(&(name, b))
}

/// The tally of `runs`.
fn compare_corpus_runs<'a>(runs: impl Iterator<Item = (&'a (String, String), usize)>) -> Tally {
    let mut tally = Tally::default();
    let at = corpus_bounds();
    for ((name, src), b) in runs {
        let Some(model) = try_model(src) else {
            tally.skip("does not build".into(), name);
            continue;
        };
        let outcome = compare(&model, &at[b]);
        tally.add(name, &at[b], outcome);
    }
    tally
}

// The builder's system equals the reference's on every corpus case and formal-verification
// sample in the subset, at one and two instances and Int ranges 0..=2 and 0..=5; the runs in
// shards by name, so that each stays in a pull request's 10 s a test. The floors over all of
// them are checked on main (`the_builder_agrees_with_the_reference_on_the_whole_corpus`).
shards!(builder_agrees_on_the_corpus, of 10:
    the_builder_agrees_with_the_reference_on_the_corpus_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_2 = 2,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_3 = 3,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_4 = 4,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_5 = 5,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_6 = 6,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_7 = 7,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_8 = 8,
    the_builder_agrees_with_the_reference_on_the_corpus_shard_9 = 9,
);

/// The shard counts of the tests above and below, for `every_corpus_run_is_in_one_shard`.
const CORPUS_SHARDS: usize = 10;
const CERTIFY_SHARDS: usize = 8;

fn builder_agrees_on_the_corpus(shard: usize, of: usize) {
    assert_eq!(of, CORPUS_SHARDS);
    let cases = corpus();
    let runs: Vec<_> = corpus_runs(&cases)
        .filter(|((name, _), b)| {
            super::in_shard(&run_key(name, *b), shard, of) && !main_only(name, *b)
        })
        .collect();
    let given = runs.len();
    let tally = compare_corpus_runs(runs.into_iter());
    tally.report(&format!("corpus shard {shard} of {of}"));
    tally.holds_every_run(given);
}

/// Every corpus run, those of `MAIN_ONLY` with them, on main only (.config/nextest.toml): the
/// floors over the whole corpus, which no shard can hold without breaking when a case is added.
#[test]
fn the_builder_agrees_with_the_reference_on_the_whole_corpus() {
    let cases = corpus();
    let tally = compare_corpus_runs(corpus_runs(&cases));
    tally.report("corpus");
    tally.holds_every_run(cases.len() * corpus_bounds().len());
    // 212 systems and 43 violated rules on 2026-11-29 (91 and 15 before keys and
    // quantifiers): a case that leaves the subset, or a subset that shrinks, shows here.
    assert!(
        tally.systems >= 205,
        "only {} systems compared",
        tally.systems
    );
    assert!(
        tally.violated >= 40,
        "only {} violated rules",
        tally.violated
    );
}

/// The shards of the corpus tests partition their runs: each run, a case at one bound, is in
/// exactly one shard; and each run of `MAIN_ONLY` is a corpus run.
#[test]
fn every_corpus_run_is_in_one_shard() {
    let cases = corpus();
    let keys: Vec<String> = corpus_runs(&cases)
        .map(|((name, _), b)| run_key(name, b))
        .collect();
    super::assert_keys_partition(keys.iter().map(String::as_str), CORPUS_SHARDS);
    let certify_keys: Vec<String> = (cases.iter())
        .flat_map(|(name, _)| (0..2).map(move |b| run_key(name, b)))
        .collect();
    super::assert_keys_partition(certify_keys.iter().map(String::as_str), CERTIFY_SHARDS);
    for (name, b) in MAIN_ONLY {
        assert!(
            corpus_runs(&cases).any(|((n, _), k)| n == name && k == b),
            "{name} at bound {b} of MAIN_ONLY is no corpus run"
        );
    }
}

// `verify --certify` (`certify_all`) on every corpus case and formal-verification sample the
// build holds to the reference, at the bound `states` defaults to and at three instances of
// the first entity beside one of the rest: no difference on the whole system or on any cone,
// and the traces of every violation pass C20 (`compare_run` counts a trace fault as a
// difference). The runs in shards by name, as above; the floors over all of them on main
// (`certify_finds_no_difference_on_the_whole_corpus`).
shards!(certify_on_the_corpus, of 8:
    certify_finds_no_difference_on_the_corpus_shard_0 = 0,
    certify_finds_no_difference_on_the_corpus_shard_1 = 1,
    certify_finds_no_difference_on_the_corpus_shard_2 = 2,
    certify_finds_no_difference_on_the_corpus_shard_3 = 3,
    certify_finds_no_difference_on_the_corpus_shard_4 = 4,
    certify_finds_no_difference_on_the_corpus_shard_5 = 5,
    certify_finds_no_difference_on_the_corpus_shard_6 = 6,
    certify_finds_no_difference_on_the_corpus_shard_7 = 7,
);

/// The bounds `certify_finds_no_difference_on_the_corpus_shard_*` certify each case at.
fn certify_bounds() -> [&'static dyn Fn(&SemanticModel) -> Bounds; 2] {
    fn one(_: &SemanticModel) -> Bounds {
        Bounds::STATES
    }
    fn per_entity(model: &SemanticModel) -> Bounds {
        let mut b = bounds(1, 3);
        if let Some((_, e)) = model.entities.iter().next() {
            b.per_entity
                .insert(e.id.clone(), NonZeroU8::new(3).expect("3 > 0"));
        }
        b
    }
    [&one, &per_entity]
}

fn certify_on_the_corpus(shard: usize, of: usize) {
    assert_eq!(of, CERTIFY_SHARDS);
    let found = certify_corpus(&certify_bounds(), |key| super::in_shard(key, shard, of));
    found.holds_every_run();
}

/// As the shards above on every run, on main only (.config/nextest.toml): the floors over the
/// whole corpus.
#[test]
fn certify_finds_no_difference_on_the_whole_corpus() {
    let found = certify_corpus(&certify_bounds(), |_| true);
    found.holds_every_run();
    // 140 whole systems and 238 cones on 2026-11-29 (68 and 82 before keys and quantifiers): a
    // subset that shrinks, or a cone left out, shows here.
    found.at_least(135, 230);
}

/// As above at the bound `verify` defaults to, on main only (.config/nextest.toml).
#[test]
fn certify_finds_no_difference_on_the_corpus_at_two_instances() {
    // 73 whole systems and 122 cones on 2026-11-29 (37 and 44 before keys and quantifiers);
    // the rest pass 20,000 states.
    let found = certify_corpus(&[&|_: &SemanticModel| Bounds::VERIFY], |_| true);
    found.at_least(70, 115);
}

/// What `certify_corpus` compared and refused.
struct Certified {
    runs: usize,
    wholes: usize,
    coned: usize,
    /// Per reason, how many runs had no whole system compared.
    refused: BTreeMap<String, usize>,
    /// Per reason, how many cones were skipped.
    cones_skipped: BTreeMap<String, usize>,
}

impl Certified {
    /// At least one whole system compared, and every run compared or refused with a reason.
    fn holds_every_run(&self) {
        assert!(self.wholes >= 1, "the shard compares no whole system");
        let refused: usize = self.refused.values().sum();
        assert_eq!(
            self.wholes + refused,
            self.runs,
            "a run was neither compared nor refused with its reason"
        );
    }

    fn at_least(&self, whole: usize, cones: usize) {
        let wholes = self.wholes;
        let coned = self.coned;
        assert!(wholes >= whole, "only {wholes} whole systems compared");
        assert!(coned >= cones, "only {coned} cones compared");
    }
}

/// `certify_all` on the corpus at each of `at`'s bounds, on the runs (a case at one bound)
/// whose `run_key` `keep` admits; fails on a difference.
fn certify_corpus(
    at: &[&dyn Fn(&SemanticModel) -> Bounds],
    keep: impl Fn(&str) -> bool,
) -> Certified {
    let mut found = Certified {
        runs: 0,
        wholes: 0,
        coned: 0,
        refused: BTreeMap::new(),
        cones_skipped: BTreeMap::new(),
    };
    let mut wrong = Vec::new();
    let cases = corpus();
    for (name, src) in &cases {
        for (k, bounds_of) in at.iter().enumerate() {
            if !keep(&run_key(name, k)) {
                continue;
            }
            found.runs += 1;
            let mut refuse = |why: &str| *found.refused.entry(why.to_string()).or_default() += 1;
            let Some(model) = try_model(src) else {
                refuse("does not build");
                continue;
            };
            let b = bounds_of(&model);
            let ts = TransitionSystem::build(&model, b.clone(), &Scope::ALL).ts;
            if ts.reference().is_none() {
                refuse("the build attached no reference");
                continue;
            }
            let mut whole = false;
            for (what, outcome) in ts.certify_all(MOST_STATES) {
                let is_whole = what == "the whole system";
                whole |= is_whole;
                match outcome {
                    Outcome::Compared { .. } if is_whole => found.wholes += 1,
                    Outcome::Compared { .. } => found.coned += 1,
                    Outcome::Skipped(why) if is_whole => {
                        *found.refused.entry(why).or_default() += 1;
                    }
                    Outcome::Skipped(why) => *found.cones_skipped.entry(why).or_default() += 1,
                    Outcome::Differs(ws) => wrong.push(format!(
                        "{name} at {}{}: {what}: {}",
                        b.instances,
                        b.per_entity_note(),
                        ws.join("; ")
                    )),
                }
            }
            assert!(whole, "{name}: certify_all reports no whole system");
        }
    }
    eprintln!(
        "certify: {} whole systems and {} cones compared of {} runs",
        found.wholes, found.coned, found.runs
    );
    for (why, n) in &found.refused {
        eprintln!("  refused {n}: {why}");
    }
    for (why, n) in &found.cones_skipped {
        eprintln!("  cones skipped {n}: {why}");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    found
}

/// The builder's system equals the reference's on random models of the subset (`gen.rs`):
/// the seeds a pull request runs.
#[test]
fn the_builder_agrees_with_the_reference_on_random_models() {
    sweep(0..300, "random 0..300");
}

/// As above on more seeds, on main only (.config/nextest.toml).
#[test]
fn the_builder_agrees_with_the_reference_on_many_random_models() {
    sweep(300..3_000, "random 300..3000");
}

// The builder's system equals the reference's on random models with keys and quantifiers
// (`gen::keyed_model`): the seeds a pull request runs, in shards as the corpus above.
shards!(keyed_models, of 3:
    the_builder_agrees_with_the_reference_on_random_keyed_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_keyed_models_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_random_keyed_models_shard_2 = 2,
);

fn keyed_models(shard: usize, of: usize) {
    let seeds = super::shard(0..200, shard, of).map(|(_, seed)| seed);
    let what = format!("keyed 0..200 shard {shard} of {of}");
    sweep_with(gen::keyed_model, seeds, &what, 7);
}

/// As above on more seeds, on main only (.config/nextest.toml).
#[test]
fn the_builder_agrees_with_the_reference_on_many_random_keyed_models() {
    sweep_with(gen::keyed_model, 200..3_000, "keyed 200..3000", 7);
}

// The builder's system equals the reference's on random models with variation columns and
// `chooses` (`gen::variant_model`), in shards as the keyed models above.
shards!(variant_models, of 2:
    the_builder_agrees_with_the_reference_on_random_variant_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_variant_models_shard_1 = 1,
);

fn variant_models(shard: usize, of: usize) {
    let seeds = super::shard(0..200, shard, of).map(|(_, seed)| seed);
    let what = format!("variant 0..200 shard {shard} of {of}");
    sweep_with(gen::variant_model, seeds, &what, 7);
}

// The builder's system equals the reference's on random models whose use cases `chooses` columns
// of every type (`gen::given_model`), in shards as the keyed models above.
shards!(given_models, of 6:
    the_builder_agrees_with_the_reference_on_random_given_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_given_models_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_random_given_models_shard_2 = 2,
    the_builder_agrees_with_the_reference_on_random_given_models_shard_3 = 3,
    the_builder_agrees_with_the_reference_on_random_given_models_shard_4 = 4,
    the_builder_agrees_with_the_reference_on_random_given_models_shard_5 = 5,
);

fn given_models(shard: usize, of: usize) {
    let seeds = super::shard(0..150, shard, of).map(|(_, seed)| seed);
    let what = format!("given 0..150 shard {shard} of {of}");
    sweep_with(gen::given_model, seeds, &what, 7);
}

// The builder's system equals the reference's on random keyed models with variations,
// `chooses` and copies (`gen::copy_model`), in shards as the keyed models above. Seed 7 alone
// takes about 1.5 s in a debug build here, so its shard takes the longest whatever their count.
shards!(copy_models, of 10:
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_2 = 2,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_3 = 3,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_4 = 4,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_5 = 5,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_6 = 6,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_7 = 7,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_8 = 8,
    the_builder_agrees_with_the_reference_on_random_copy_models_shard_9 = 9,
);

fn copy_models(shard: usize, of: usize) {
    let seeds = super::shard(0..60, shard, of).map(|(_, seed)| seed);
    let what = format!("copy 0..60 shard {shard} of {of}");
    sweep_with(gen::copy_model, seeds, &what, 6);
}

// The builder's system equals the reference's on random models with a split use case
// (`gen::split_model`): its steps, run marks and `Earlier` rows (D10); in shards as the keyed
// models above. Seed 110 alone takes about 1.4 s in a debug build here, as seed 7 of the copies.
shards!(split_models, of 12:
    the_builder_agrees_with_the_reference_on_random_split_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_2 = 2,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_3 = 3,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_4 = 4,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_5 = 5,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_6 = 6,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_7 = 7,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_8 = 8,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_9 = 9,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_10 = 10,
    the_builder_agrees_with_the_reference_on_random_split_models_shard_11 = 11,
);

fn split_models(shard: usize, of: usize) {
    let seeds = super::shard(0..150, shard, of).map(|(_, seed)| seed);
    let what = format!("split 0..150 shard {shard} of {of}");
    sweep_with(gen::split_model, seeds, &what, 6);
}

// The builder's system equals the reference's on random models with a use case two or three of
// whose APIs write one entity (`gen::same_row_model`): the later step goes on with the run's
// row, and the use case's lines apply to it once (D10).
shards!(same_row_models, of 4:
    the_builder_agrees_with_the_reference_on_random_same_row_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_same_row_models_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_random_same_row_models_shard_2 = 2,
    the_builder_agrees_with_the_reference_on_random_same_row_models_shard_3 = 3,
);

fn same_row_models(shard: usize, of: usize) {
    let seeds = super::shard(0..300, shard, of).map(|(_, seed)| seed);
    let what = format!("same row 0..300 shard {shard} of {of}");
    sweep_with(gen::same_row_model, seeds, &what, 5);
}

// The builder's system equals the reference's on random models with an `after(UC).assert`
// that reads the row a guard's `.along(..)` path joins (`gen::after_model`, D17): the
// assertions' names and which of them some step breaks; in shards as the keyed models above.
shards!(after_models, of 4:
    the_builder_agrees_with_the_reference_on_random_after_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_after_models_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_random_after_models_shard_2 = 2,
    the_builder_agrees_with_the_reference_on_random_after_models_shard_3 = 3,
);

fn after_models(shard: usize, of: usize) {
    let seeds = super::shard(0..200, shard, of).map(|(_, seed)| seed);
    let what = format!("after 0..200 shard {shard} of {of}");
    sweep_with(gen::after_model, seeds, &what, 6);
}

// The builder's system equals the reference's on random models whose guard reads an
// `.along(..)` path of two to four entities of a tree of keys, at times ending in a brace
// (`gen::path_model`, D6), some with an `after` read along it (D17); in shards as above.
shards!(path_models, of 4:
    the_builder_agrees_with_the_reference_on_random_path_models_shard_0 = 0,
    the_builder_agrees_with_the_reference_on_random_path_models_shard_1 = 1,
    the_builder_agrees_with_the_reference_on_random_path_models_shard_2 = 2,
    the_builder_agrees_with_the_reference_on_random_path_models_shard_3 = 3,
);

fn path_models(shard: usize, of: usize) {
    let seeds = super::shard(0..120, shard, of).map(|(_, seed)| seed);
    let what = format!("path 0..120 shard {shard} of {of}");
    sweep_with(gen::path_model, seeds, &what, 5);
}

fn sweep(seeds: std::ops::Range<u64>, what: &str) {
    sweep_with(gen::model, seeds, what, 9);
}

/// The models of `seeds` from `gen`, each compared; at least `tenths` of them in the subset.
fn sweep_with(
    gen: fn(u64) -> (String, Bounds),
    seeds: impl IntoIterator<Item = u64>,
    what: &str,
    tenths: usize,
) {
    let mut tally = Tally::default();
    let mut invalid = Vec::new();
    let mut count: usize = 0;
    for seed in seeds {
        count += 1;
        let (src, b) = gen(seed);
        if std::env::var("RDRA_REF_SEED").is_ok_and(|s| s == seed.to_string()) {
            eprintln!("seed {seed}:\n{src}");
        }
        let Some(model) = try_model(&src) else {
            invalid.push(seed);
            continue;
        };
        let outcome = compare(&model, &b);
        tally.add(&format!("seed {seed}"), &b, outcome);
        if !tally.wrong.is_empty() {
            eprintln!("seed {seed}:\n{src}");
            break;
        }
    }
    tally.report(what);
    assert!(
        invalid.is_empty(),
        "the generator wrote models that do not build: seeds {invalid:?}"
    );
    assert!(
        tally.systems * 10 >= count * tenths,
        "{what}: only {} of {count} compared",
        tally.systems
    );
    assert!(
        tally.violated * 5 >= tally.systems,
        "{what}: few violated rules"
    );
}

/// Values past a byte (claim N2): a nullable Int written `present` at `--int-range-max 255`
/// takes 256 values beside null, and a nullable Enum of 256 values has 257. A build that
/// accepts either must reach the top value as itself, not as null; at 254 values (where no
/// byte wraps) the comparison must run and agree.
#[test]
fn a_value_past_a_byte_is_not_wrapped() {
    let int = "entity Item \"item\" {\n  id: Int @pk\n  n: Int @null\n}\n\
               usecase Make \"make\"\nusecase Fill \"fill\"\n\
               creates(Make, Item)\nsets(Fill, Item.n == present)\n\
               forbidden(Item, n > 253)\n";
    let values: Vec<String> = (0..256).map(|i| format!("v{i}")).collect();
    let wide_enum = |k: usize| {
        format!(
            "entity Item \"item\" {{\n  id: Int @pk\n  e: Enum({}) @null\n}}\n\
             usecase Make \"make\"\nusecase Fill \"fill\"\n\
             creates(Make, Item)\nsets(Fill, Item.e == v{})\n\
             forbidden(Item, e == v{})\n",
            values[..k].join(", "),
            k - 1,
            k - 1
        )
    };
    let mut tally = Tally::default();
    let cases = [
        ("nullable Int", int.to_string(), 254, true),
        ("nullable Int", int.to_string(), 255, false),
        ("nullable Enum of 255", wide_enum(255), 5, true),
        ("nullable Enum of 256", wide_enum(256), 5, false),
    ];
    for (name, src, int_max, must_compare) in cases {
        let model = try_model(&src).expect("the model builds");
        let b = bounds(1, int_max);
        let outcome = compare(&model, &b);
        // Past a byte the build may refuse the model, and nothing else may stop the comparison.
        let ok = match &outcome {
            Outcome::Compared { violated: 1, .. } => true,
            Outcome::Skipped(why) => !must_compare && why.starts_with("the build refuses it"),
            _ => false,
        };
        assert!(
            ok || matches!(outcome, Outcome::Differs(_)),
            "{name} at {int_max}: neither compared with its rule broken nor refused by the build"
        );
        tally.add(name, &b, outcome);
    }
    tally.report("a value past a byte");
}

/// D2: a variation column that only a temporal property names has a variable, in the
/// reference as in the build (`build/naming.rs` reads every property). The reference named a
/// column only where a comparison or a write read it, so it held such a column at its base
/// where the build moved it, and the build's probe reported the difference as a tool error.
#[test]
fn a_column_only_a_property_names_has_a_variable() {
    let src = |property: &str| {
        format!(
            "variation Channel \"channel\" {{\n  web\n  mail\n}}\n\
             entity Request \"request\" {{\n  id: Int @pk\n  channel: Channel\n  \
             done: Bool @default(false)\n}}\n\
             usecase Submit \"submit\"\nusecase Close \"close\"\n\
             creates(Submit, Request)\nsets(Close, Request.done == true)\n\
             property P {property}\n"
        )
    };
    let cases = [
        ("always", src("always(Request.channel == web)")),
        ("unchanged", src("unchanged(Request.channel)")),
    ];
    let mut tally = Tally::default();
    for (name, src) in &cases {
        let model = try_model(src).unwrap_or_else(|| panic!("{name}: the model builds"));
        for n in [1, 2] {
            let b = bounds(n, 1);
            let outcome = compare(&model, &b);
            if let Outcome::Skipped(why) = &outcome {
                panic!("{name} at {n}: skipped: {why}");
            }
            tally.add(name, &b, outcome);
        }
    }
    tally.report("a column only a property names");
    assert_eq!(tally.systems, 2 * cases.len());
}

/// D3: a `@default` that is no integer gives the unset value, so a non-null number column
/// with `@default(null)` starts at 0, in the reference as in the build; a nullable one
/// starts at null. The reference read the non-null one's base as null, and the build's probe
/// reported the initial states as a tool error.
#[test]
fn a_non_null_number_column_with_a_null_default_starts_unset() {
    let src = |column: &str| {
        format!(
            "entity Item \"item\" {{\n  id: Int @pk\n  {column} @default(null)\n  \
             st: Enum(a, b) @default(a)\n}}\n\
             usecase Go \"go\"\n\
             transitions(Go, Item.st, a -> b)\n\
             forbidden(Item, f > 0)\n"
        )
    };
    let cases = [
        ("Int", src("f: Int")),
        ("Money", src("f: Money")),
        ("nullable Int", src("f: Int @null")),
    ];
    let mut tally = Tally::default();
    for (name, src) in &cases {
        let model = try_model(src).unwrap_or_else(|| panic!("{name}: the model builds"));
        let b = bounds(1, 2);
        let outcome = compare(&model, &b);
        if let Outcome::Skipped(why) = &outcome {
            panic!("{name}: skipped: {why}");
        }
        tally.add(name, &b, outcome);
    }
    tally.report("a null default on a number column");
    assert_eq!(tally.systems, cases.len());
}

/// `holds(..).along(..)` (#77) and a path that ends in a brace (#688): the builder links the
/// hops of the path on the action's rows, the reference reads one row per path entity linked
/// on each hop's key, and the two agree at one and two instances. The models are those of
/// `along_branches.rs`: a brace from a grant no step binds, the same comparisons split into
/// two plain paths, a brace from the row a step writes, plain paths to one sibling, and a
/// path from a created row through its parent.
#[test]
fn the_builder_agrees_with_the_reference_on_along_paths() {
    use super::along_branches::{BRANCH, GRANTS, SESSION, SPLIT};
    let session = |guard: &str| SESSION.replace("{GUARD}", guard).replace("{EXTRA}", "");
    let cases = [
        ("grants, brace", GRANTS.replace("{GUARD}", BRANCH)),
        ("grants, split", GRANTS.replace("{GUARD}", SPLIT)),
        ("grants, no guard", GRANTS.replace("{GUARD}", "")),
        (
            "session, brace",
            session(".along(Session, Grant, {Access, Refresh})"),
        ),
        (
            "session, brace of three",
            session(".along(Grant, {Session, Access, Refresh})"),
        ),
        (
            "session, plain to the access token",
            session(".along(Session, Grant, Access)"),
        ),
        (
            "session, plain to the refresh token",
            session(".along(Session, Grant, Refresh)"),
        ),
        (
            "session, from a created token",
            session(".along(Session, Grant, {Access, Refresh})").replace(
                "applies_to(CanResume, Resume)",
                "applies_to(CanResume, IssueAccess)",
            ),
        ),
    ];
    let mut tally = Tally::default();
    for (name, src) in &cases {
        let model = try_model(src).unwrap_or_else(|| panic!("{name}: the model builds"));
        for n in [1, 2] {
            let b = bounds(n, 1);
            let outcome = compare(&model, &b);
            if let Outcome::Skipped(why) = &outcome {
                panic!("{name} at {n}: skipped: {why}");
            }
            tally.add(name, &b, outcome);
        }
    }
    tally.report("along paths");
    assert_eq!(tally.systems, 2 * cases.len());
}

/// A row a step creates on an `.optional()` key binds the parent a `.when` guard of one of its
/// writes reads along a path, as it binds one the use case's own guard reads (D7 `Parent`): the
/// build linked such a row only for the use case's guards, so the `.when` path never held and
/// the step never ran, where the reference ran it. The step creates the row alone, and beside
/// a child of it (the parent is then the other row's).
#[test]
fn a_when_along_a_path_binds_a_created_rows_optional_parent() {
    let src = |writes: &str, path: &str| {
        format!(
            "entity G \"G\" {{\n  id: Int @pk\n  c: Bool @default(true)\n}}\n\
             entity D \"D\" {{\n  id: Int @pk\n  n: Int @null\n}}\n\
             entity A \"A\" {{\n  id: Int @pk\n  n: Int @null\n}}\n\
             relate(A, G, N:1).optional()\nrelate(D, A, N:1)\n\
             usecase MakeG \"make\"\ncreates(MakeG, G)\n\
             usecase Go \"go\"\n{writes}\
             condition Q \"q\"\nholds(Q, G.c == true).along({path})\n"
        )
    };
    let cases = [
        (
            "alone",
            src("creates(Go, A)\nsets(Go, A.n == 1).when(Q)\n", "A, G"),
        ),
        (
            "beside a child",
            src(
                "creates(Go, D)\ncreates(Go, A)\nsets(Go, D.n == 1).when(Q)\n",
                "D, A, G",
            ),
        ),
    ];
    let mut tally = Tally::default();
    for (name, src) in &cases {
        let model = try_model(src).unwrap_or_else(|| panic!("{name}: the model builds"));
        for n in [1, 2] {
            let b = bounds(n, 1);
            let built = TransitionSystem::build(&model, b.clone(), &Scope::ALL);
            let run = (built.ts.decoded_run(MOST_STATES)).expect("a run");
            assert!(
                run.edges.iter().any(|(_, a, _)| a == "Go"),
                "{name} at {n}: Go never steps"
            );
            let outcome = compare(&model, &b);
            if let Outcome::Skipped(why) = &outcome {
                panic!("{name} at {n}: skipped: {why}");
            }
            tally.add(name, &b, outcome);
        }
    }
    tally.report("a .when path through a created row's optional parent");
    assert_eq!(tally.systems, 2 * cases.len());
}
