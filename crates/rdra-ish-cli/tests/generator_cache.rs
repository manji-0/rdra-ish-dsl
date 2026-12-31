//! `codegen` and `check --code` read what the run before explored when the model, the options
//! and the bounds have not changed, and print what they print without it. Each test keeps its
//! cache in a directory of its own (`XDG_CACHE_HOME`).

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/samples.rs"]
mod samples;
#[path = "common/scratch.rs"]
mod scratch;
use samples::repo;
use scratch::scratch;

/// The exit status, stdout, stderr, and the traces file when the run wrote one.
type Printed = (Option<i32>, String, String, Option<String>);

struct Bench {
    dir: PathBuf,
}

impl Bench {
    fn new(name: &str) -> Self {
        Bench { dir: scratch(name) }
    }

    fn cache(&self) -> PathBuf {
        self.dir.join("cache")
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Printed {
        let traces = self.dir.join("traces.txt");
        let _ = std::fs::remove_file(&traces);
        let mut command = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
        for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("RDRA_ISH_")) {
            command.env_remove(name);
        }
        let out = (command
            .current_dir(repo())
            .env("XDG_CACHE_HOME", self.cache()))
        .envs(env.iter().copied())
        .args(args)
        .output()
        .expect("rdra-ish runs");
        let text = |bytes| String::from_utf8(bytes).unwrap();
        let written = std::fs::read_to_string(&traces).ok();
        (
            out.status.code(),
            text(out.stdout),
            text(out.stderr),
            written,
        )
    }

    fn codegen(&self, model: &Path, more: &[&str], env: &[(&str, &str)]) -> Printed {
        let traces = self.dir.join("traces.txt");
        let args = ["codegen", model.to_str().unwrap(), "--conformance"];
        let args = [&args[..], &[traces.to_str().unwrap()], more].concat();
        self.run(&args, env)
    }

    fn entries(&self, kind: &str) -> Vec<PathBuf> {
        match std::fs::read_dir(self.cache().join("rdra-ish").join(kind)) {
            Ok(dir) => dir.map(|e| e.unwrap().path()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Changes the bounds line of the kept states and the text of the kept traces, and leaves
    /// their keys: a run that prints a change read that entry, and one that does not explored.
    fn plant(&self) {
        let edit = |kind: &str, change: &dyn Fn(&mut serde_json::Value)| {
            for file in self.entries(kind) {
                let mut entry = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                change(&mut entry);
                std::fs::write(file, entry.to_string()).unwrap();
            }
        };
        edit("reached", &|e| e["value"][0] = "planted bounds".into());
        edit("traces", &|e| e["value"]["text"] = "# planted\n".into());
    }

    /// A copy of a passing sample that a test can edit.
    fn model(&self) -> PathBuf {
        let file = self.dir.join("order.rdra");
        let sample = repo().join("samples/formal-verification/order.rdra");
        std::fs::copy(sample, &file).unwrap();
        file
    }
}

const RUST: &[&str] = &["--lang", "rust"];

fn read_states(printed: &Printed) -> bool {
    printed.1.contains("planted bounds")
}

fn read_traces(printed: &Printed) -> bool {
    printed.3.as_deref().unwrap().contains("# planted")
}

/// Kept explorations change nothing codegen writes: each language writes the same of `model`
/// without them, as it keeps them, and as it reads them.
fn writes_the_same(name: &str, model: &str, langs: &[&str]) {
    let bench = Bench::new(name);
    let model = Path::new(model);
    for lang in langs {
        let lang = ["--lang", lang];
        let off = [("RDRA_ISH_NO_EXPLORATION_CACHE", "1")];
        let without = bench.codegen(model, &lang, &off);
        assert_eq!(without.0, Some(0), "{}", without.2);
        assert_eq!(bench.codegen(model, &lang, &[]), without, "kept");
        assert_eq!(bench.codegen(model, &lang, &[]), without, "read");
    }
    let kept = |kind| bench.entries(kind).len();
    assert_eq!(kept("reached"), 1, "every language reads one");
    assert_eq!(kept("traces"), langs.len(), "one a language");
}

#[test]
fn kept_explorations_change_nothing_of_an_order() {
    writes_the_same(
        "generator_order",
        "samples/formal-verification/order.rdra",
        &["rust", "ts", "go"],
    );
}

#[test]
fn kept_explorations_change_nothing_of_a_shop() {
    writes_the_same("generator_shop", "samples/ec-site", &["rust", "ts", "go"]);
}

#[test]
fn kept_explorations_change_nothing_of_an_inbox() {
    writes_the_same(
        "generator_inbox",
        "samples/patterns/webhook_inbox",
        &["rust"],
    );
}

#[test]
fn an_unchanged_model_is_not_explored_again() {
    let bench = Bench::new("generator_hit");
    let model = bench.model();
    let first = bench.codegen(&model, RUST, &[]);
    assert!(!read_states(&first) && !read_traces(&first));
    bench.plant();
    let again = bench.codegen(&model, RUST, &[]);
    assert!(read_states(&again) && read_traces(&again));
    let off = [("RDRA_ISH_NO_EXPLORATION_CACHE", "1")];
    assert_eq!(bench.codegen(&model, RUST, &off), first);
}

/// `check` explores what the generator reads, so generating after it explores for the traces
/// alone.
#[test]
fn codegen_reads_the_states_of_the_check_before_it() {
    let bench = Bench::new("generator_after_check");
    let model = bench.model();
    let check = ["check", model.to_str().unwrap()];
    assert_eq!(bench.run(&check, &[]).0, Some(0));
    bench.plant();
    assert!(read_states(&bench.codegen(&model, RUST, &[])));
    // At other bounds `check` reached other states.
    let bench = Bench::new("generator_after_other_check");
    let model = bench.model();
    let check = ["check", model.to_str().unwrap(), "--int-range-max", "3"];
    assert_eq!(bench.run(&check, &[]).0, Some(0));
    bench.plant();
    assert!(!read_states(&bench.codegen(&model, RUST, &[])));
}

#[test]
fn an_edited_model_is_explored_again() {
    let bench = Bench::new("generator_edit");
    let model = bench.model();
    bench.codegen(&model, RUST, &[]);
    bench.plant();
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, format!("{text}\n// edited\n")).unwrap();
    let edited = bench.codegen(&model, RUST, &[]);
    assert!(!read_states(&edited) && !read_traces(&edited));
    assert_eq!(bench.entries("reached").len(), 1, "replaced");
    assert_eq!(bench.entries("traces").len(), 1, "replaced");
}

/// The traces call the functions as the options print them, so other options write them anew.
#[test]
fn other_options_write_the_traces_again() {
    let bench = Bench::new("generator_options");
    let model = bench.model();
    bench.codegen(&model, RUST, &[]);
    bench.plant();
    let capped = [RUST, &["--conformance-states", "3"]].concat();
    let capped = bench.codegen(&model, &capped, &[]);
    assert!(read_states(&capped) && !read_traces(&capped));
}

/// The bounds and the ceilings come from `rdra.toml`, which no source file holds.
#[test]
fn a_changed_manifest_is_read() {
    let bench = Bench::new("generator_manifest");
    let model = bench.model();
    let manifest = |more: &str| {
        let text = format!("[model]\nname = \"m\"\n\n{more}\n");
        std::fs::write(bench.dir.join("rdra.toml"), text).unwrap();
    };
    manifest("");
    bench.codegen(&model, RUST, &[]);
    bench.plant();
    manifest("[code.ceilings]\ndefault = 100");
    let ceilings = bench.codegen(&model, RUST, &[]);
    assert!(read_states(&ceilings) && !read_traces(&ceilings));
    bench.plant();
    manifest("[check.instances]\nOrder = 2");
    let two = bench.codegen(&model, RUST, &[]);
    assert_eq!(two.0, Some(0), "{}", two.2);
    assert!(!read_states(&two) && !read_traces(&two));
}

#[test]
fn a_model_check_rejects_keeps_nothing() {
    let bench = Bench::new("generator_rejected");
    let model = repo().join("samples/formal-verification-fail/order.rdra");
    for _ in 0..2 {
        let (code, _, stderr, _) = bench.codegen(&model, RUST, &[]);
        assert_eq!(code, Some(1), "{stderr}");
        assert!(stderr.contains("refusing to generate code"), "{stderr}");
        assert!(bench.entries("reached").is_empty());
    }
}

#[test]
fn a_damaged_entry_is_explored_again() {
    let bench = Bench::new("generator_damaged");
    let model = bench.model();
    let first = bench.codegen(&model, RUST, &[]);
    for file in [bench.entries("reached"), bench.entries("traces")].concat() {
        let whole = std::fs::read(&file).unwrap();
        std::fs::write(&file, &whole[..whole.len() / 2]).unwrap();
    }
    assert_eq!(bench.codegen(&model, RUST, &[]), first);
}
