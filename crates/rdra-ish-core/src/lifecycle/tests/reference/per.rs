//! `entity X @per(Parent)` (#689) is sugar: the system it builds is the explicit encoding's
//! (docs/theory/semantics.md, "Entities per parent"), which these tests hold it to without
//! reading `analysis::per`. Random models (`gen::per_pair`) are written both ways, the explicit
//! one by hand, and must build the same `TransitionSystem` (`ts_dump`, the lossless dump the
//! Lean checks read); `samples/microblog-oidc`, whose tokens are `@per(Grant)`, must build the
//! system its explicit form on main did, kept as `microblog_protocol_explicit.rdra`. The
//! reference interpreter reads the `@per` models on its own (`RefModel::read` checks the
//! expansion's start, `per_start`), and the sweep holds the builder to it.

use std::path::{Path, PathBuf};

use super::{gen, sweep_with, try_model, Scope, TransitionSystem};
use crate::lifecycle::diag::Severity;
use crate::lifecycle::Bounds;

/// Each random `@per` model and its explicit encoding build without an error, and build the
/// same system.
#[test]
fn per_builds_the_system_of_its_explicit_encoding_on_random_models() {
    let mut compared = 0;
    for seed in 0..400 {
        let (sugar, explicit, bounds) = gen::per_pair(seed);
        let at = |src: &str| {
            let model = try_model(src).unwrap_or_else(|| panic!("seed {seed} has errors:\n{src}"));
            let built = TransitionSystem::build(&model, bounds.clone(), &Scope::ALL);
            let refused = (built.diags.iter()).any(|d| d.diag.severity() == Severity::Error);
            (!refused).then(|| built.ts.ts_dump())
        };
        let (a, b) = (at(&sugar), at(&explicit));
        assert_eq!(
            a, b,
            "seed {seed}: @per and its explicit encoding differ\n{sugar}\n---\n{explicit}"
        );
        compared += usize::from(a.is_some());
    }
    assert!(compared >= 350, "only {compared} of 400 built");
}

// The builder's system equals the reference's on the random `@per` models.
#[test]
fn the_builder_agrees_with_the_reference_on_random_per_models() {
    sweep_with(gen::per_model, 0..200, "per 0..200", 10);
}

fn microblog_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/microblog-oidc");
    let mut out = Vec::new();
    for dir in ["shared", "buc"] {
        for f in std::fs::read_dir(root.join(dir))
            .expect("sample dir")
            .flatten()
        {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "rdra") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// `samples/microblog-oidc` named its member entity `MemberAccount` because an actor `Member`
/// took the name (#689). Named `Member` beside the actor, the entity builds the same system,
/// up to the name: every entity slot reads the entity, the `performs` slots the actor.
#[test]
fn microblog_oidc_builds_the_same_system_with_its_entity_named_as_its_actor() {
    let files = microblog_files();
    let mut overlay = std::collections::HashMap::new();
    for path in &files {
        let src = std::fs::read_to_string(path).expect("a sample file");
        overlay.insert(path.clone(), src.replace("MemberAccount", "Member"));
    }
    let apart = crate::load_project(&files, None).expect("apart").model;
    let clash = crate::load_project(&files, Some(&overlay))
        .expect("clashing")
        .model;
    assert!(clash.actors.values().any(|a| a.id == "Member"));
    assert!(clash.entities.values().any(|e| e.id == "Member"));
    for bounds in [Bounds::STATES, Bounds::VERIFY] {
        let a = TransitionSystem::build(&apart, bounds.clone(), &Scope::ALL).ts;
        let b = TransitionSystem::build(&clash, bounds, &Scope::ALL).ts;
        let a = (a.ts_dump().to_string())
            .replace("MemberAccount", "Member")
            .replace("memberaccount", "member");
        assert_eq!(a, b.ts_dump().to_string(), "the clash changed the system");
    }
}

/// `samples/microblog-oidc` with its tokens `@per(Grant)` builds the transition system its
/// explicit encoding on main built, at the bounds `check` and `verify` use.
#[test]
fn microblog_oidc_with_per_builds_the_system_of_its_explicit_form() {
    let files = microblog_files();
    let protocol = (files.iter())
        .find(|p| p.ends_with("shared/protocol.rdra"))
        .expect("the protocol file")
        .clone();
    let sugar = std::fs::read_to_string(&protocol).expect("the protocol file");
    assert!(
        sugar.contains("@per(Grant)"),
        "the sample no longer uses @per"
    );
    let explicit = include_str!("../microblog_protocol_explicit.rdra");
    assert!(!explicit.contains("@per"));
    let overlay = [(protocol, explicit.to_string())].into_iter().collect();
    let with = crate::load_project(&files, None).expect("with @per").model;
    let without = crate::load_project(&files, Some(&overlay))
        .expect("explicit")
        .model;
    assert_eq!(with.per_keys.len(), 3);
    assert!(without.per_keys.is_empty());
    for bounds in [Bounds::STATES, Bounds::VERIFY] {
        let a = TransitionSystem::build(&with, bounds.clone(), &Scope::ALL).ts;
        let b = TransitionSystem::build(&without, bounds, &Scope::ALL).ts;
        assert_eq!(
            a.ts_dump(),
            b.ts_dump(),
            "@per changed the transition system"
        );
    }
}
