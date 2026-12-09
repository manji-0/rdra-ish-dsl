//! `codegen <MODEL> --replay <CASE>` (experimental, docs/design/pbt-conformance.md,
//! "Attributing a failure"): a case in the traces format followed through the model's step
//! relation at as many rows per entity as it names. The cases under
//! `tests/fixtures/codegen/replay/` run against `conformance.rdra`; each says what it shows.
//!
//! The planted faults that need fast-check (a core edited so the model port answers wrong,
//! and a service bug the property finds) are in `codegen_pbt.rs`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

#[path = "common/output.rs"]
mod output;
use output::text;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn replay(case: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .arg("--replay")
        .arg(fixtures().join("replay").join(case))
        .output()
        .expect("runs rdra-ish")
}

/// The verdict word of the last line, and the exit code.
fn verdict(out: &Output) -> (String, Option<i32>) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last = stdout.lines().last().unwrap_or_default();
    let word = last
        .strip_prefix("verdict: ")
        .and_then(|r| r.split(':').next())
        .unwrap_or_default()
        .to_string();
    (word, out.status.code())
}

/// Two orders, the second id created first, refusals, and interleavings: the model agrees,
/// so a service that fails the case is wrong.
#[test]
fn a_run_of_the_model_points_at_the_service() {
    for case in ["agrees.txt", "seeded.txt"] {
        let out = replay(case);
        assert_eq!(
            verdict(&out),
            ("service".to_string(), Some(0)),
            "{case}: {}",
            text(&out)
        );
    }
    let seeded = text(&replay("seeded.txt"));
    assert!(
        seeded.contains("the seed is reached from an initial state in 2 call(s)"),
        "{seeded}"
    );
    let agrees = text(&replay("agrees.txt"));
    assert!(
        agrees.contains(
            "at Customer=1 Order=2 Shipment=1 row(s) per entity; the seed is an initial state"
        ),
        "{agrees}"
    );
}

/// A case whose answer is not the model's points at the core or the model port's store, and
/// names the line.
#[test]
fn an_answer_the_model_does_not_give_points_at_the_core() {
    for (case, line, why) in [
        (
            "wrong-state.txt",
            15,
            "the model's move with these arguments reaches:\n  Customer 1\n  Order 102 status=paid paid_at=+ qty=2 customer_id=1",
        ),
        ("wrong-refusal.txt", 12, "the model runs it, to:"),
        ("wrong-kind.txt", 12, "the model refuses it with Rejected, not NotEnabled"),
        ("wrong-run.txt", 15, "the model refuses it: no move takes these arguments"),
        (
            "wrong-interleave.txt",
            16,
            "the second call leaves every row the first call writes as it read it",
        ),
    ] {
        let out = replay(case);
        let shown = text(&out);
        assert_eq!(verdict(&out), ("core".to_string(), Some(1)), "{case}: {shown}");
        assert!(
            shown.contains(&format!("the model disagrees at line {line},")),
            "{case}: {shown}"
        );
        assert!(shown.contains(why), "{case}: {shown}");
    }
}

/// A case the model cannot hold shows neither wrong.
#[test]
fn a_case_outside_the_model_points_at_neither() {
    for (case, why) in [
        (
            "outside-seed.txt",
            "the seed is no state the model reaches at the seed's bounds",
        ),
        ("outside-action.txt", "the port has no action Refund"),
    ] {
        let out = replay(case);
        let shown = text(&out);
        assert_eq!(
            verdict(&out),
            ("outside".to_string(), Some(1)),
            "{case}: {shown}"
        );
        assert!(shown.contains(why), "{case}: {shown}");
    }
}

/// `-` reads the case from stdin; a file that is not a case is an error, not a verdict.
#[test]
fn replay_reads_stdin_and_refuses_a_file_that_is_no_case() {
    let case = std::fs::read(fixtures().join("replay/agrees.txt")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .args(["--replay", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("runs rdra-ish");
    child.stdin.take().unwrap().write_all(&case).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        verdict(&out),
        ("service".to_string(), Some(0)),
        "{}",
        text(&out)
    );

    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .arg("--replay")
        .arg(fixtures().join("conformance.rdra"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        text(&out).contains("does not start with `# rdra-ish conformance traces 5`"),
        "{}",
        text(&out)
    );
    assert!(!text(&out).contains("verdict:"), "{}", text(&out));
}

/// `--replay` takes the model and the case only.
#[test]
fn replay_takes_no_generator_flags() {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .args(["--lang", "ts", "--replay"])
        .arg(fixtures().join("replay/agrees.txt"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
}
