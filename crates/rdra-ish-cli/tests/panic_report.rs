//! A panic of the CLI prints as a tool bug (`panic_report.rs`), once, and exits 101.

use std::process::{Command, Output};

/// `rdra-ish files` with the panic `RDRA_ISH_PLANT_PANIC=<plant>` plants.
fn planted(plant: &str) -> (Output, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("files")
        .env("RDRA_ISH_PLANT_PANIC", plant)
        .env_remove("RUST_BACKTRACE")
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (out, stderr)
}

const LABEL: &str = concat!(
    "tool error: rdra-ish ",
    env!("CARGO_PKG_VERSION"),
    " panicked at "
);

#[test]
fn a_panic_prints_the_tool_bug_label_and_its_message_and_exits_101() {
    let (out, stderr) = planted("main");
    assert_eq!(out.status.code(), Some(101), "{stderr}");
    let first = stderr.lines().next().unwrap_or_default();
    assert!(first.starts_with(LABEL), "{stderr}");
    assert!(
        first.ends_with(
            "(a tool bug, not a finding about the model); please report it at https://github.com/manji-0/rdra-ish-dsl/issues with the command and the model"
        ),
        "{stderr}"
    );
    assert!(
        stderr
            .lines()
            .any(|l| l == "a panic planted by RDRA_ISH_PLANT_PANIC"),
        "the message prints verbatim on its own line: {stderr}"
    );
    assert!(stderr.contains("thread 'main' "), "{stderr}");
    assert!(stderr.contains("RUST_BACKTRACE=1"), "{stderr}");
}

/// Every worker panics, and the scope they ran in panics again on the main thread; only
/// the first panic prints, and a `shadow:` message keeps its line.
#[test]
fn a_worker_panic_prints_once() {
    let (out, stderr) = planted("workers");
    assert_eq!(out.status.code(), Some(101), "{stderr}");
    assert_eq!(stderr.matches(LABEL).count(), 1, "{stderr}");
    assert_eq!(stderr.matches(" panicked at ").count(), 2, "{stderr}");
    let message = "shadow: a panic planted in a worker by RDRA_ISH_PLANT_PANIC";
    assert_eq!(
        stderr.lines().filter(|l| *l == message).count(),
        1,
        "{stderr}"
    );
    assert!(!stderr.contains("thread 'main' "), "{stderr}");
    assert!(!stderr.contains("a scoped thread panicked"), "{stderr}");
}

/// A reader that closes a stream before the run prints to it ends the run quietly: no tool
/// bug, and not a success either.
#[test]
fn a_closed_reader_is_no_tool_bug() {
    let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/clinic-ops");
    let mut run = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["fmt", sample])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("rdra-ish runs");
    drop(run.stdout.take());
    let out = run.wait_with_output().expect("rdra-ish ends");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert_eq!(out.status.code(), Some(141));
}
