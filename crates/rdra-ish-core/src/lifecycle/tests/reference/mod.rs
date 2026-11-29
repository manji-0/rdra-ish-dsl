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

mod gen;
mod plants;
mod proofs;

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

/// The sums of the first and of the second members of `floors`.
const fn sums(floors: &[(usize, usize)]) -> (usize, usize) {
    let (mut a, mut b, mut i) = (0, 0, 0);
    while i < floors.len() {
        a += floors[i].0;
        b += floors[i].1;
        i += 1;
    }
    (a, b)
}

// The builder's system equals the reference's on every corpus case and formal-verification
// sample in the subset, at one and two instances and Int ranges 0..=2 and 0..=5; the corpus
// in shards, so that each stays in a pull request's 10 s a test.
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

/// Per shard, at least how many systems it compares and how many violated rules it finds.
/// 212 systems and 43 violated rules on 2026-11-29 (91 and 15 before keys and quantifiers),
/// at least 205 and 40 over the shards and the runs of `MAIN_ONLY` (a system and a violated
/// rule each): a case that leaves the subset, or a subset that shrinks, shows here.
const CORPUS_AT_LEAST: [(usize, usize); 10] = [
    (16, 2),
    (20, 3),
    (21, 4),
    (21, 5),
    (20, 2),
    (20, 4),
    (21, 4),
    (23, 5),
    (21, 5),
    (20, 4),
];
const _: () = assert!(
    sums(&CORPUS_AT_LEAST).0 + MAIN_ONLY.len() >= 205
        && sums(&CORPUS_AT_LEAST).1 + MAIN_ONLY.len() >= 40
);

/// The bounds of each corpus run: a case at one of them.
fn corpus_bounds() -> [Bounds; 3] {
    [bounds(1, 5), bounds(2, 5), bounds(2, 2)]
}

/// The corpus runs (a case and an index into `corpus_bounds`) the shards leave to
/// `the_builder_agrees_with_the_reference_on_the_largest_corpus_runs`, on main only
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

fn builder_agrees_on_the_corpus(shard: usize, of: usize) {
    // A shard holds runs, a case at one of the bounds, so that a large case spreads over
    // shards; the runs of `MAIN_ONLY` are left to the test below.
    let cases = corpus();
    let runs = super::shard(corpus_runs(&cases), shard, of)
        .map(|(_, run)| run)
        .filter(|((name, _), b)| !main_only(name, *b));
    let tally = compare_corpus_runs(runs);
    tally.report(&format!("corpus shard {shard} of {of}"));
    let (systems, violated) = CORPUS_AT_LEAST[shard];
    assert!(
        tally.systems >= systems,
        "only {} systems compared",
        tally.systems
    );
    assert!(
        tally.violated >= violated,
        "only {} violated rules",
        tally.violated
    );
}

/// The runs of `MAIN_ONLY`, which the shards above leave out, on main only
/// (.config/nextest.toml); its one-instance run stays in a shard. Each names a corpus case
/// and is compared, so the shards and this test together cover every run.
#[test]
fn the_builder_agrees_with_the_reference_on_the_largest_corpus_runs() {
    let cases = corpus();
    let runs: Vec<_> = corpus_runs(&cases)
        .filter(|((name, _), b)| main_only(name, *b))
        .collect();
    assert_eq!(
        runs.len(),
        MAIN_ONLY.len(),
        "a run of MAIN_ONLY is no corpus run"
    );
    let tally = compare_corpus_runs(runs.into_iter());
    tally.report("the largest corpus runs");
    assert_eq!(
        tally.systems,
        MAIN_ONLY.len(),
        "a run of MAIN_ONLY was skipped"
    );
    assert_eq!(
        tally.violated,
        MAIN_ONLY.len(),
        "a run of MAIN_ONLY lost its violated rule"
    );
}

// `verify --certify` (`certify_all`) on every corpus case and formal-verification sample the
// build holds to the reference, at the bound `states` defaults to and at three instances of
// the first entity beside one of the rest: no difference on the whole system or on any cone,
// and the traces of every violation pass C20 (`compare_run` counts a trace fault as a
// difference). The corpus in shards, as above.
shards!(certify_on_the_corpus, of 7:
    certify_finds_no_difference_on_the_corpus_shard_0 = 0,
    certify_finds_no_difference_on_the_corpus_shard_1 = 1,
    certify_finds_no_difference_on_the_corpus_shard_2 = 2,
    certify_finds_no_difference_on_the_corpus_shard_3 = 3,
    certify_finds_no_difference_on_the_corpus_shard_4 = 4,
    certify_finds_no_difference_on_the_corpus_shard_5 = 5,
    certify_finds_no_difference_on_the_corpus_shard_6 = 6,
);

/// Per shard, at least how many whole systems and cones it compares. 140 whole systems and 238
/// cones on 2026-11-29 (68 and 82 before keys and quantifiers), at least 135 and 230 over the
/// shards: a subset that shrinks, or a cone left out, shows here.
const CERTIFY_AT_LEAST: [(usize, usize); 7] = [
    (19, 31),
    (18, 33),
    (21, 39),
    (19, 37),
    (20, 36),
    (22, 32),
    (16, 22),
];
const _: () = assert!(sums(&CERTIFY_AT_LEAST).0 >= 135 && sums(&CERTIFY_AT_LEAST).1 >= 230);

fn certify_on_the_corpus(shard: usize, of: usize) {
    let one = |_: &SemanticModel| Bounds::STATES;
    let per_entity = |model: &SemanticModel| {
        let mut b = bounds(1, 3);
        if let Some((_, e)) = model.entities.iter().next() {
            b.per_entity
                .insert(e.id.clone(), NonZeroU8::new(3).expect("3 > 0"));
        }
        b
    };
    let (whole, cones) = CERTIFY_AT_LEAST[shard];
    certify_corpus(&[&one, &per_entity], (shard, of), whole, cones);
}

/// As above at the bound `verify` defaults to, on main only (.config/nextest.toml).
#[test]
fn certify_finds_no_difference_on_the_corpus_at_two_instances() {
    // 73 whole systems and 122 cones on 2026-11-29 (37 and 44 before keys and quantifiers);
    // the rest pass 20,000 states.
    certify_corpus(&[&|_: &SemanticModel| Bounds::VERIFY], (0, 1), 70, 115);
}

/// `certify_all` on the corpus at each of `at`'s bounds, the runs (a case at one bound) of
/// shard `shard.0` of `shard.1`; at least `whole` whole systems and `cones` cones compared.
fn certify_corpus(
    at: &[&dyn Fn(&SemanticModel) -> Bounds],
    (shard, of): (usize, usize),
    whole: usize,
    cones: usize,
) {
    let (mut wholes, mut coned, mut wrong) = (0, 0, Vec::new());
    let cases = corpus();
    let runs = (0..cases.len()).flat_map(|case| (0..at.len()).map(move |b| (case, b)));
    for (_, (case, bounds_of)) in super::shard(runs, shard, of) {
        let (name, src) = &cases[case];
        let Some(model) = try_model(src) else {
            continue;
        };
        let b = at[bounds_of](&model);
        let ts = TransitionSystem::build(&model, b.clone(), &Scope::ALL).ts;
        if ts.reference().is_none() {
            continue;
        }
        for (what, found) in ts.certify_all(MOST_STATES) {
            match found {
                Outcome::Compared { .. } if what == "the whole system" => wholes += 1,
                Outcome::Compared { .. } => coned += 1,
                Outcome::Skipped(_) => {}
                Outcome::Differs(ws) => wrong.push(format!(
                    "{name} at {}{}: {what}: {}",
                    b.instances,
                    b.per_entity_note(),
                    ws.join("; ")
                )),
            }
        }
    }
    eprintln!("certify: {wholes} whole systems and {coned} cones compared");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(wholes >= whole, "only {wholes} whole systems compared");
    assert!(coned >= cones, "only {coned} cones compared");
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
