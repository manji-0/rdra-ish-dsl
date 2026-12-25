//! `diagram --kind state` and `export --kind tla` read the exploration of the run before when
//! the model has not changed, and print what they print without it. Each test keeps its cache
//! in a directory of its own (`XDG_CACHE_HOME`).

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/samples.rs"]
mod samples;
#[path = "common/scratch.rs"]
mod scratch;
use samples::repo;
use scratch::scratch;

type Printed = (Option<i32>, String, String);

fn run(args: &[&str], cache: &Path, env: &[(&str, &str)]) -> Printed {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("RDRA_ISH_")) {
        command.env_remove(name);
    }
    let out = (command.current_dir(repo()).env("XDG_CACHE_HOME", cache))
        .envs(env.iter().copied())
        .args(args)
        .output()
        .expect("rdra-ish runs");
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

fn state_diagram(model: &Path, cache: &Path) -> Printed {
    let model = model.to_str().unwrap();
    run(&["diagram", model, "--kind", "state"], cache, &[])
}

fn entries(cache: &Path) -> Vec<PathBuf> {
    match std::fs::read_dir(cache.join("rdra-ish/explorations")) {
        Ok(dir) => dir.map(|e| e.unwrap().path()).collect(),
        Err(_) => Vec::new(),
    }
}

/// Changes what the one entry says of the model, and leaves its key: a run that prints the
/// change read the entry, and one that does not explored.
fn plant(cache: &Path) {
    let [file] = &entries(cache)[..] else {
        panic!("one entry");
    };
    let mut entry: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    entry["errors"] = serde_json::json!([
        { "name": "Planted", "message": "planted", "is_deadlock": false }
    ]);
    std::fs::write(file, entry.to_string()).unwrap();
}

/// A copy of a passing sample that a test can edit.
fn model(dir: &Path) -> PathBuf {
    let file = dir.join("order.rdra");
    let sample = repo().join("samples/formal-verification/order.rdra");
    std::fs::copy(sample, &file).unwrap();
    file
}

#[test]
fn a_kept_exploration_changes_nothing_an_output_prints() {
    let dir = scratch("exploration_same_output");
    let models = [
        "samples/ec-site",
        "samples/formal-verification/order.rdra",
        "samples/formal-verification-fail/order.rdra",
        "samples/formal-verification/deadlock.rdra",
        "samples/formal-verification/unwitnessed_state.rdra",
    ];
    for (i, model) in models.into_iter().enumerate() {
        let cache = dir.join(i.to_string());
        let args = ["diagram", model, "--kind", "state"];
        let without = run(&args, &cache, &[("RDRA_ISH_NO_EXPLORATION_CACHE", "1")]);
        assert!(entries(&cache).is_empty(), "{model}: the cache is off");
        assert_eq!(run(&args, &cache, &[]), without, "{model}: explored");
        assert_eq!(entries(&cache).len(), 1, "{model}: kept");
        assert_eq!(run(&args, &cache, &[]), without, "{model}: read back");
    }
}

#[test]
fn an_unchanged_model_is_not_explored_again() {
    let dir = scratch("exploration_hit");
    let (cache, model) = (dir.join("cache"), model(&dir));
    assert_eq!(state_diagram(&model, &cache).0, Some(0));
    plant(&cache);
    let (code, _, stderr) = state_diagram(&model, &cache);
    assert_eq!(code, Some(1), "the entry's error refuses the diagram");
    assert!(stderr.contains("error[Planted]: planted"), "{stderr}");
    let out = dir.join("tla");
    let export = ["export", model.to_str().unwrap(), "--kind", "tla", "--out"];
    let (_, _, stderr) = run(
        &[&export[..], &[out.to_str().unwrap()]].concat(),
        &cache,
        &[],
    );
    assert!(stderr.contains("the lifecycle has 1 error(s)"), "{stderr}");
}

/// Any edit of the text explores again, a comment too, and the edited model takes the entry's
/// place, so the entry never answers for the text it was not written for.
#[test]
fn an_edited_model_is_explored_again() {
    let dir = scratch("exploration_edit");
    let (cache, model) = (dir.join("cache"), model(&dir));
    let first = state_diagram(&model, &cache);
    plant(&cache);
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, format!("{text}\n// edited\n")).unwrap();
    assert_eq!(state_diagram(&model, &cache), first, "explored");
    assert_eq!(
        entries(&cache).len(),
        1,
        "the edited model's entry replaced it"
    );
    std::fs::write(&model, &text).unwrap();
    assert_eq!(state_diagram(&model, &cache), first, "explored again");
}

/// A run that passed its memory limit keeps nothing, and a whole exploration answers under any
/// limit that the run stays within: no exploration reads the limit.
#[test]
fn an_exploration_past_the_memory_limit_is_not_kept() {
    let dir = scratch("exploration_stopped");
    let (cache, model) = (dir.join("cache"), model(&dir));
    let manifest = |memory: &str| {
        let text = format!("[model]\nname = \"m\"\n\n[check]\nmemory = \"{memory}\"\n");
        std::fs::write(dir.join("rdra.toml"), text).unwrap();
    };
    manifest("1MiB");
    let (code, _, stderr) = state_diagram(&model, &cache);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("memory limit 1MiB reached"), "{stderr}");
    assert_eq!(entries(&cache).len(), 0);

    manifest("4GiB");
    let (code, _, stderr) = state_diagram(&model, &cache);
    assert_eq!(code, Some(0), "{stderr}");
    plant(&cache);
    manifest("5GiB");
    let (_, _, stderr) = state_diagram(&model, &cache);
    assert!(stderr.contains("Planted"), "read, not explored\n{stderr}");
}

#[test]
fn a_damaged_entry_is_explored_again() {
    let dir = scratch("exploration_damaged");
    let (cache, model) = (dir.join("cache"), model(&dir));
    let first = state_diagram(&model, &cache);
    let file = entries(&cache).remove(0);
    let whole = std::fs::read(&file).unwrap();
    std::fs::write(&file, &whole[..whole.len() / 2]).unwrap();
    assert_eq!(state_diagram(&model, &cache), first);
    assert_eq!(std::fs::read(&file).unwrap(), whole, "written again");
}
