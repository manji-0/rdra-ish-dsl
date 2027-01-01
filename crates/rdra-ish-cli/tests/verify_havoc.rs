//! `verify --havoc-split` (#682) against `verify` without it: the same verdict for every safety
//! cone and the same result, on models where the split decides cones, where it refines, and
//! where it leaves a real counterexample to the cone (docs/theory/cones.md, Theorem A29).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

#[path = "common/root.rs"]
mod root;
use root::repo;

/// What a run prints of its safety cones and its result: each cone's verdict by name, the
/// result, and the cones its havoc split decided and left to the cone.
#[derive(Debug, Default, PartialEq, Eq)]
struct Verdicts {
    cones: BTreeMap<String, String>,
    result: String,
}

struct Run {
    verdicts: Verdicts,
    decided: usize,
    left: usize,
}

fn verify(input: &Path, havoc: bool) -> Run {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    cmd.arg("verify").arg(input).arg("--no-prove");
    if havoc {
        cmd.arg("--havoc-split");
    }
    let out = cmd.output().expect("rdra-ish runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("havoc split of a cone failed its check"),
        "{}: {stderr}",
        input.display()
    );
    let mut run = Run {
        verdicts: Verdicts::default(),
        decided: 0,
        left: 0,
    };
    for line in stdout.lines() {
        if let Some(result) = line.strip_prefix("result: ") {
            run.verdicts.result = result.to_string();
        }
        let Some((cone, rest)) = line.split_once(' ') else {
            continue;
        };
        let Some(verdict) = rest.split("]: ").nth(1) else {
            continue;
        };
        if !cone.starts_with("Cone_") {
            continue;
        }
        let verdict = verdict.split(" (").next().unwrap_or(verdict);
        run.verdicts
            .cones
            .insert(cone.to_string(), verdict.to_string());
        run.decided += usize::from(rest.contains("decided on its havoc split"));
        run.left += usize::from(rest.contains("the havoc split did not decide it"));
    }
    run
}

/// Runs each input both ways and holds the verdicts equal. Returns the cones the split decided
/// and the cones it left to their own run, over all inputs.
fn same_verdicts(inputs: &[&str]) -> (usize, usize) {
    let (mut decided, mut left) = (0, 0);
    for input in inputs {
        let path = repo().join(input);
        let plain = verify(&path, false);
        let split = verify(&path, true);
        assert_eq!(
            plain.decided + plain.left,
            0,
            "{input}: no split without the flag"
        );
        assert_eq!(plain.verdicts, split.verdicts, "{input}");
        decided += split.decided;
        left += split.left;
    }
    (decided, left)
}

/// Small models: the split decides cones of two generated models (one after refining), leaves
/// a real counterexample of a third and of a corpus case to the cone, and changes no verdict.
#[test]
fn the_havoc_split_keeps_every_verdict_of_small_models() {
    let (decided, left) = same_verdicts(&[
        "crates/rdra-ish-cli/tests/fixtures/havoc/gen_seed5.rdra",
        "crates/rdra-ish-cli/tests/fixtures/havoc/gen_seed27.rdra",
        "crates/rdra-ish-cli/tests/fixtures/havoc/gen_seed17.rdra",
        "crates/rdra-ish-cli/tests/engine_corpus/safety_null_derived_in.rdra",
        "crates/rdra-ish-cli/tests/engine_corpus/classes_each_step.rdra",
        "samples/ec-site",
        "samples/formal-verification/check_unmet.rdra",
        "samples/formal-verification/after_assert_unmet.rdra",
    ]);
    assert!(decided >= 3 && left >= 2, "{decided} decided, {left} left");
}

/// The samples whose cones the split decides: microblog-oidc, clinic-ops (a cone of 85,154
/// states decided on one of 21) and patent-ops.
#[test]
fn the_havoc_split_keeps_every_verdict_of_the_samples() {
    let (decided, _) = same_verdicts(&[
        "samples/microblog-oidc",
        "samples/clinic-ops",
        "samples/patent-ops",
    ]);
    assert!(decided >= 12, "{decided} cones decided on the split");
}

/// Every case of the engine corpus: one cone is split there, and its candidate is real.
#[test]
fn the_havoc_split_keeps_every_verdict_of_the_corpus() {
    let corpus = repo().join("crates/rdra-ish-cli/tests/engine_corpus");
    let mut cases: Vec<String> = std::fs::read_dir(&corpus)
        .expect("the corpus")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rdra"))
        .map(|p| {
            p.strip_prefix(repo())
                .expect("in the repo")
                .display()
                .to_string()
        })
        .collect();
    cases.sort();
    assert!(cases.len() >= 90, "{} cases", cases.len());
    let cases: Vec<&str> = cases.iter().map(String::as_str).collect();
    let (_, left) = same_verdicts(&cases);
    assert!(left >= 1, "{left} cones left to their own run");
}
