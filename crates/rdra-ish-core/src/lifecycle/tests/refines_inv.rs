//! The refinement by an invariant (`refines(..).invariant(..)`, Theorem R6 of
//! docs/theory/refinement.md): with z3 for any number of rows (`Pair::prove_local`), and at the
//! bounds on the invariant's states (`Pair::check_bounded`), on the fixtures
//! `crates/rdra-ish-cli/tests/fixtures/refines/inv_*.rdra`, with faults planted in each to show
//! the checks that catch them. Without `z3` on PATH (or `RDRA_Z3`) the z3 tests are skipped
//! with a printed reason; `RDRA_REQUIRE_Z3=1` turns the skip into a failure.

use std::path::PathBuf;

use super::*;
use crate::lifecycle::planted::dropping;
use crate::lifecycle::prove::{Obligation, ProveOptions, Refinement, Z3};
use crate::lifecycle::refines::{LocalKind, Pair};

fn z3() -> Option<PathBuf> {
    let found = std::env::var_os("RDRA_Z3").map(PathBuf::from).or_else(|| {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|d| d.join("z3"))
            .find(|p| p.is_file())
    });
    if found.is_none() {
        assert!(
            std::env::var("RDRA_REQUIRE_Z3").as_deref() != Ok("1"),
            "RDRA_REQUIRE_Z3=1 but z3 is not on PATH (run inside `nix develop`)"
        );
        println!("skipped: z3 is not on PATH");
    }
    found
}

/// The pair of the fixture `name`, at one instance per entity.
fn pair(name: &str) -> Pair {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../rdra-ish-cli/tests/fixtures/refines");
    let load = |p: PathBuf| {
        let project = crate::load_project(&[p], None).expect("a model");
        assert!(project.diags.iter().all(|d| d.is_warning));
        project.model
    };
    let low = load(dir.join(format!("{name}.rdra")));
    let decl = low.refines.clone().expect("a block");
    let high = load(dir.join(&decl.path));
    match Pair::build(
        &low,
        &decl,
        &high,
        Bounds::uniform(std::num::NonZeroU8::MIN, 5),
    ) {
        Ok(p) => p,
        Err(ps) => panic!("{name}: {ps:?}"),
    }
}

fn prove(z3: &std::path::Path, p: &Pair) -> Refinement {
    let mut solvers = [Z3::start(z3).expect("z3 starts")];
    p.prove_local(&mut solvers, ProveOptions::default())
        .expect("z3 answers")
}

/// The sample's invariant establishes the refinement for any number of rows; each way it can
/// fail does not, and names the part: an initial state outside it, a step that leaves it, a
/// mapped step whose guard falls short of its use case's on a state of it no search reaches,
/// and one that does on a reachable state.
#[test]
fn the_invariant_establishes_the_refinement_or_names_what_fails() {
    let Some(z3) = z3() else { return };
    let ok = pair("inv_ok");
    let r = prove(&z3, &ok);
    assert!(r.refines(&ok.targets()), "{r:?}");
    assert!(r.validated.complete && r.validated.moves > 0 && r.validated.missed == 0);
    for (name, inductive) in [
        ("inv_init", false),
        ("inv_open", false),
        ("inv_weak", true),
        ("inv_guard", true),
    ] {
        let p = pair(name);
        let r = prove(&z3, &p);
        assert!(!r.refines(&p.targets()), "{name}");
        assert_eq!(r.inductive(), inductive, "{name}");
        assert!(r.faults.is_empty(), "{name}: {:?}", r.faults);
    }
}

/// A total in the refined model puts out of scope the use case whose condition reads it, and no
/// other.
#[test]
fn a_total_of_the_refined_model_leaves_out_the_use_case_it_guards_alone() {
    let Some(z3) = z3() else { return };
    let p = pair("inv_total");
    let r = prove(&z3, &p);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
    let left_out: Vec<&str> = (p.low.actions().iter().zip(&r.actions))
        .filter(|(_, o)| matches!(o, Obligation::OutOfScope(_)))
        .map(|(a, _)| a.name.as_str())
        .collect();
    assert_eq!(left_out, ["RecvConfirmOk"], "{:?}", r.actions);
    assert!(
        (r.actions.iter()).all(|o| !matches!(o, Obligation::Fails(_) | Obligation::Unknown)),
        "{:?}",
        r.actions
    );
    assert!(r.actions.iter().any(|o| matches!(o, Obligation::Holds)));
}

/// A fault planted in the lifting of the refined model's step, its guards dropped, makes z3
/// accept `RecvConfirmOk` as `Confirm` where the refined model's guard does not hold. The
/// translation validation reads the lifted condition on the moves from every state of the kept
/// set at the bounds, reached or not, so it reports a fault and nothing is claimed both where a
/// reachable move shows it (inv_guard.rdra) and where only an unreached state of the invariant
/// does (inv_weak.rdra).
#[test]
fn a_lifting_that_drops_the_refined_models_guards_is_caught_on_the_moves() {
    let Some(z3) = z3() else { return };
    for name in ["inv_guard", "inv_weak"] {
        let p = pair(name);
        let r = dropping("refines_lift_guards", || prove(&z3, &p));
        assert!(!r.faults.is_empty(), "{name}: {r:?}");
        assert!(!r.refines(&p.targets()), "{name}");
    }
    // Unplanted, the kept set's states at the bounds are read too.
    let r = prove(&z3, &pair("inv_ok"));
    assert_eq!(r.validated.kept_states, Some(12), "{:?}", r.validated);
}

/// The bounded check names the same parts at the bounds, and a fault planted in it, a closure
/// it skips, accepts the invariant that SendPlace leaves.
#[test]
fn the_bounded_check_names_each_failure_and_a_skipped_closure_accepts_too_much() {
    let kinds = |name: &str| -> Vec<LocalKind> {
        let b = pair(name).check_bounded(1 << 20);
        assert!(b.complete, "{name}");
        b.failures.into_iter().map(|f| f.kind).collect()
    };
    assert!(pair("inv_ok").check_bounded(1 << 20).refines());
    assert_eq!(kinds("inv_init"), [LocalKind::InitOutside]);
    assert_eq!(kinds("inv_open"), [LocalKind::Leaves, LocalKind::Leaves]);
    let step = |k: &[LocalKind]| {
        k.iter()
            .all(|k| matches!(k, LocalKind::Step { high } if high == "Confirm"))
    };
    assert!(step(&kinds("inv_weak")) && !kinds("inv_weak").is_empty());
    let planted = dropping("refines_inv_open", || {
        pair("inv_open").check_bounded(1 << 20)
    });
    assert!(planted.refines(), "{:?}", planted.failures);
    // A universe past the cap decides nothing.
    let capped = pair("inv_ok").check_bounded(3);
    assert!(!capped.complete && !capped.refines());
}
