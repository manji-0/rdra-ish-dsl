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

/// The builder's system equals the reference's on every corpus case and formal-verification
/// sample in the subset, at one and two instances and Int ranges 0..=2 and 0..=5.
#[test]
fn the_builder_agrees_with_the_reference_on_the_corpus() {
    let mut tally = Tally::default();
    for (name, src) in corpus() {
        let Some(model) = try_model(&src) else {
            tally.skip("does not build".into(), &name);
            continue;
        };
        for b in [bounds(1, 5), bounds(2, 5), bounds(2, 2)] {
            let outcome = compare(&model, &b);
            tally.add(&name, &b, outcome);
        }
    }
    tally.report("corpus");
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

/// `verify --certify` (`certify_all`) on every corpus case and formal-verification sample the
/// build holds to the reference, at the bound `states` defaults to and at three instances of
/// the first entity beside one of the rest: no difference on the whole system or on any cone,
/// and the traces of every violation pass C20 (`compare_run` counts a trace fault as a
/// difference).
#[test]
fn certify_finds_no_difference_on_the_corpus() {
    let one = |_: &SemanticModel| Bounds::STATES;
    let per_entity = |model: &SemanticModel| {
        let mut b = bounds(1, 3);
        if let Some((_, e)) = model.entities.iter().next() {
            b.per_entity
                .insert(e.id.clone(), NonZeroU8::new(3).expect("3 > 0"));
        }
        b
    };
    // 140 whole systems and 238 cones on 2026-11-29 (68 and 82 before keys and quantifiers): a
    // subset that shrinks, or a cone left out, shows here.
    certify_corpus(&[&one, &per_entity], 135, 230);
}

/// As above at the bound `verify` defaults to, on main only (.config/nextest.toml).
#[test]
fn certify_finds_no_difference_on_the_corpus_at_two_instances() {
    // 73 whole systems and 122 cones on 2026-11-29 (37 and 44 before keys and quantifiers);
    // the rest pass 20,000 states.
    certify_corpus(&[&|_: &SemanticModel| Bounds::VERIFY], 70, 115);
}

/// `certify_all` on the corpus at each of `at`'s bounds; at least `whole` whole systems and
/// `cones` cones compared.
fn certify_corpus(at: &[&dyn Fn(&SemanticModel) -> Bounds], whole: usize, cones: usize) {
    let (mut wholes, mut coned, mut wrong) = (0, 0, Vec::new());
    for (name, src) in corpus() {
        let Some(model) = try_model(&src) else {
            continue;
        };
        for bounds_of in at {
            let b = bounds_of(&model);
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

/// The builder's system equals the reference's on random models with keys and quantifiers
/// (`gen::keyed_model`): the seeds a pull request runs.
#[test]
fn the_builder_agrees_with_the_reference_on_random_keyed_models() {
    sweep_with(gen::keyed_model, 0..200, "keyed 0..200", 7);
}

/// As above on more seeds, on main only (.config/nextest.toml).
#[test]
fn the_builder_agrees_with_the_reference_on_many_random_keyed_models() {
    sweep_with(gen::keyed_model, 200..3_000, "keyed 200..3000", 7);
}

/// The builder's system equals the reference's on random models with variation columns and
/// `chooses` (`gen::variant_model`).
#[test]
fn the_builder_agrees_with_the_reference_on_random_variant_models() {
    sweep_with(gen::variant_model, 0..200, "variant 0..200", 7);
}

/// The builder's system equals the reference's on random keyed models with variations,
/// `chooses` and copies (`gen::copy_model`).
#[test]
fn the_builder_agrees_with_the_reference_on_random_copy_models() {
    sweep_with(gen::copy_model, 0..100, "copy 0..100", 6);
}

/// The builder's system equals the reference's on random models with a split use case
/// (`gen::split_model`): its steps, run marks and `Earlier` rows (D10).
#[test]
fn the_builder_agrees_with_the_reference_on_random_split_models() {
    sweep_with(gen::split_model, 0..150, "split 0..150", 6);
}

fn sweep(seeds: std::ops::Range<u64>, what: &str) {
    sweep_with(gen::model, seeds, what, 9);
}

/// The models of `seeds` from `gen`, each compared; at least `tenths` of them in the subset.
fn sweep_with(
    gen: fn(u64) -> (String, Bounds),
    seeds: std::ops::Range<u64>,
    what: &str,
    tenths: usize,
) {
    let mut tally = Tally::default();
    let mut invalid = Vec::new();
    let count = seeds.end - seeds.start;
    for seed in seeds {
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
        tally.systems * 10 >= count as usize * tenths,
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
