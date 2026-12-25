//! `verify` prints the result of an earlier run when nothing it reads changed, and checks
//! again when anything did. Each test keeps its cache in a directory of its own
//! (`XDG_CACHE_HOME`).

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/samples.rs"]
mod samples;
#[path = "common/scratch.rs"]
mod scratch;
use samples::repo;
use scratch::scratch;

const NOTE: &str = "note: (cached) ";

#[derive(Clone, Debug, PartialEq)]
struct Printed {
    code: Option<i32>,
    out: String,
    /// Without the note.
    err: String,
}

/// `rdra-ish verify <args>`: what it printed, and whether it said `(cached)`.
fn verify(args: &[&str], dir: &Path, cache: &Path, env: &[(&str, &str)]) -> (Printed, bool) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("RDRA_ISH_")) {
        command.env_remove(name);
    }
    let out = (command.current_dir(dir).env("XDG_CACHE_HOME", cache))
        .envs(env.iter().copied())
        .arg("verify")
        .args(args)
        .output()
        .expect("rdra-ish runs");
    let text = |bytes| String::from_utf8(bytes).unwrap();
    let err = text(out.stderr);
    let (notes, rest): (Vec<&str>, Vec<&str>) = err
        .split_inclusive('\n')
        .partition(|line| line.starts_with(NOTE));
    let printed = Printed {
        code: out.status.code(),
        out: text(out.stdout),
        err: rest.concat(),
    };
    (printed, !notes.is_empty())
}

fn entries(cache: &Path) -> Vec<PathBuf> {
    match std::fs::read_dir(cache.join("rdra-ish/verify")) {
        Ok(dir) => dir.map(|e| e.unwrap().path()).collect(),
        Err(_) => Vec::new(),
    }
}

/// A project of one passing sample that a test can edit.
fn project(dir: &Path) -> PathBuf {
    let file = dir.join("order.rdra");
    let sample = repo().join("samples/formal-verification/order.rdra");
    std::fs::copy(sample, &file).unwrap();
    file
}

/// A second run prints what the first printed and ends as it ended: a pass, a violation with
/// its counterexample, and a deadlock, as text and as JSON.
#[test]
fn a_second_run_prints_the_first_ones_result() {
    let dir = scratch("verify_cache_same");
    for (sample, code) in [("order", 0), ("check_unmet", 1), ("deadlock", 1)] {
        let model = format!("samples/formal-verification/{sample}.rdra");
        for format in ["text", "json"] {
            let args = [model.as_str(), "--no-prove", "--format", format];
            let (first, cached) = verify(&args, &repo(), &dir, &[]);
            assert_eq!(
                (first.code, cached),
                (Some(code), false),
                "{sample} {format}"
            );
            assert_eq!(
                verify(&args, &repo(), &dir, &[]),
                (first, true),
                "{sample} {format}"
            );
        }
    }
}

/// Each input the result depends on, changed alone, checks again; the unchanged command
/// after it still reads its own entry.
#[test]
fn a_changed_input_checks_again() {
    let dir = scratch("verify_cache_inputs");
    let (cache, model) = (dir.join("cache"), project(&dir));
    let run = |args: &[&str], env: &[(&str, &str)]| {
        let args = [&["order.rdra", "--no-prove"], args].concat();
        verify(&args, &dir, &cache, env).1
    };
    assert!(!run(&[], &[]));
    assert!(run(&[], &[]));
    for args in [
        &["--instance-count", "1"][..],
        &["--instances", "Order=1"],
        &["--int-range-max", "4"],
        &["--max-states", "1000000"],
        &["--max-patterns", "9"],
        &["--temporal-budget", "299"],
        &["--deny-undecided"],
        &["--havoc-split"],
        &["--no-refines-skip"],
        &["--memory", "1GiB"],
        &["--work", "400000000"],
        &["--entity", "Order"],
        &["--format", "json"],
    ] {
        assert!(!run(args, &[]), "{args:?} reads the plain run's entry");
        assert!(run(args, &[]), "{args:?} is not kept");
    }
    assert!(!run(&["--no-cache"], &[]));
    assert!(!run(&[], &[("RDRA_ISH_NO_VERIFY_CACHE", "1")]));
    assert!(!run(&[], &[("RDRA_ISH_NO_REDUCE", "1")]));
    assert!(run(&[], &[]));

    let manifest = dir.join("rdra.toml");
    let toml = "[model]\nroots = [\"order.rdra\"]\n[verify]\ninstances = { Order = 1 }\n";
    std::fs::write(&manifest, toml).unwrap();
    assert!(!run(&[], &[]), "the manifest sets the bounds");
    std::fs::remove_file(&manifest).unwrap();

    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, format!("{text}\n// a comment\n")).unwrap();
    assert!(!run(&[], &[]), "the source changed");
    std::fs::write(&model, text).unwrap();
    assert!(!run(&[], &[]), "the edit replaced the entry");
}

/// An edit that breaks a rule is found, though the model passed the run before.
#[test]
fn an_edit_that_breaks_the_model_is_found() {
    let dir = scratch("verify_cache_edit");
    let samples = repo().join("samples/formal-verification");
    let (cache, model) = (dir.join("cache"), project(&dir));
    let args = ["order.rdra", "--no-prove"];
    assert_eq!(verify(&args, &dir, &cache, &[]).0.code, Some(0));
    std::fs::copy(samples.join("check_unmet.rdra"), &model).unwrap();
    let (broken, cached) = verify(&args, &dir, &cache, &[]);
    assert_eq!((broken.code, cached), (Some(1), false), "{broken:?}");
}

/// The proof's z3 is part of the key: another one, one whose version changed behind the same
/// script, and none at all each check again. The stand-in is no solver, so a proof that starts
/// it fails, and a failed run is not kept either.
#[cfg(unix)]
#[test]
fn another_z3_checks_again() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("verify_cache_z3");
    let cache = dir.join("cache");
    project(&dir);
    let args = ["order.rdra"];
    let none = [("PATH", ""), ("RDRA_Z3", "")];
    let (first, _) = verify(&args, &dir, &cache, &none);
    assert!(first.err.contains("the proof was skipped"), "{first:?}");
    assert_eq!(verify(&args, &dir, &cache, &none), (first, true));

    let z3 = dir.join("z3");
    std::fs::write(&z3, "#!/bin/sh\necho 'Z3 version 0.0.0'\n").unwrap();
    std::fs::set_permissions(&z3, std::fs::Permissions::from_mode(0o755)).unwrap();
    let kept = entries(&cache);
    for _ in 0..2 {
        let (_, cached) = verify(&args, &dir, &cache, &[("RDRA_Z3", z3.to_str().unwrap())]);
        assert!(!cached);
    }
    assert_eq!(entries(&cache), kept, "a run the proof failed is kept");
}

/// A run that left something undecided is not kept, whether it passed with a warning or a
/// violation came first, and neither is one that writes specs or compares with the reference.
#[test]
fn an_undecided_run_is_not_kept() {
    let dir = scratch("verify_cache_undecided");
    let (cache, specs) = (dir.join("cache"), dir.join("specs"));
    project(&dir);
    for args in [
        &["--max-states", "2"][..],
        &["--max-states", "2", "--deny-undecided"],
        &["--certify"],
        &["-o", specs.to_str().unwrap()],
        &["--no-cache"],
    ] {
        let args = [&["order.rdra", "--no-prove"], args].concat();
        verify(&args, &dir, &cache, &[]);
        assert_eq!(entries(&cache), Vec::<PathBuf>::new(), "{args:?}");
    }
}

/// A damaged entry, or one of another key under the same name, costs a run and no more.
#[test]
fn a_damaged_or_foreign_entry_checks_again() {
    let dir = scratch("verify_cache_damaged");
    let cache = dir.join("cache");
    project(&dir);
    let args = ["order.rdra", "--no-prove"];
    let (first, _) = verify(&args, &dir, &cache, &[]);
    let [file] = &entries(&cache)[..] else {
        panic!("one entry");
    };
    let whole = std::fs::read_to_string(file).unwrap();
    let mut foreign: serde_json::Value = serde_json::from_str(&whole).unwrap();
    foreign["key"]["tool"] = "another build".into();
    for text in [&whole[..whole.len() / 2], "", &foreign.to_string()] {
        std::fs::write(file, text).unwrap();
        assert_eq!(verify(&args, &dir, &cache, &[]), (first.clone(), false));
        assert_eq!(verify(&args, &dir, &cache, &[]), (first.clone(), true));
    }
}
